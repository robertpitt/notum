import Foundation
import PDFKit

@main
struct Smoke {
    // Exercise the C struct boundary on both the host and simulator.
    static func checkWorkspace() {
        let phone = notum_layout(390, 844, 1, 180, 1, 0.5, true)
        precondition(phone.sheet && !phone.horizontal && !phone.sidebar && phone.sidebar_width == 0)
        precondition(phone.source_width == 390 && phone.source_height == 352)
        precondition(phone.modes && phone.save && phone.open && !phone.export_pdf)
        precondition(phone.editing && !phone.reading && phone.formatting)
        let largeText = notum_layout(390, 844, 2, 300, 2, 0.5, false)
        precondition(!largeText.modes && largeText.reading && !largeText.editing)
        let tablet = notum_layout(1280, 800, 1, 180, 1, 0.6, true)
        precondition(tablet.horizontal && tablet.sidebar && tablet.sidebar_width == 280)
        precondition(tablet.source_width == 600 && tablet.source_height == 660)
        precondition(tablet.editing && tablet.reading && tablet.fit && tablet.tools)
        precondition(tablet.export_pdf && tablet.documents && tablet.new_document)
    }

    static func main() async throws {
        var args = Array(CommandLine.arguments.dropFirst())
        #if targetEnvironment(simulator)
        guard !args.isEmpty, FileManager.default.changeCurrentDirectoryPath(args.removeFirst()) else {
            fatalError("The simulator smoke test needs the workspace directory.")
        }
        if args.first == "--qualify" {
            try await MobileQualification.run(Array(args.dropFirst()))
            return
        }
        #endif
        checkWorkspace()
        let source = try String(contentsOfFile: "examples/kitchen-sync.notum", encoding: .utf8)
        let highlighter = Highlighter()
        let runs = try await highlighter.runs(source)
        let text = source as NSString
        guard runs.first?.italic == true,
              runs.allSatisfy({ Int($0.location) + Int($0.length) <= text.length }),
              runs.contains(where: {
                  let range = NSRange(location: Int($0.location), length: Int($0.length))
                  return $0.bold && text.substring(with: range).contains("theme")
              }), try await highlighter.runs("").isEmpty else {
            fatalError("Syntax highlights failed")
        }
        let compiler = Compiler()
        let bytes = try await compiler.render(source)
        guard let document = PDFDocument(data: bytes), document.pageCount > 1,
              document.string?.contains("Kitchen") == true else {
            fatalError("Kitchen Sync preview failed")
        }
        do {
            _ = try await compiler.render("@include(\"missing.notum\")")
            fatalError("A standalone document must not read sibling files")
        } catch ProjectError.diagnostic(let message) {
            precondition(!message.isEmpty)
        }
        _ = try await compiler.render("Café")
        print("Kitchen Sync passed with \(document.pageCount) pages")
        let scratch = URL(fileURLWithPath: "build/ios", isDirectory: true).absoluteURL
            .appending(component: UUID().uuidString, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: scratch) }
        try versions(in: scratch)
        try await recovery(in: scratch)
        try await projects(in: scratch, compiler: compiler)
        try await publication(compiler: compiler)
        #if targetEnvironment(simulator)
        try await documents(in: scratch)
        #endif
        if args.count == 2 {
            let input = URL(fileURLWithPath: args[0]).absoluteURL
            let output = URL(fileURLWithPath: args[1]).absoluteURL
            let temporary = output.deletingLastPathComponent()
            let file = try await compiler.importProject(input, into: temporary, temporary: temporary)
            defer { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
            let project = ProjectFolder(file.deletingLastPathComponent())
            let source = try String(contentsOf: file, encoding: .utf8)
            let data = try await compiler.render(source, file: file, project: project, output: .project)
            try data.write(to: output, options: .withoutOverwriting)
            print("Rebuilt \(file.lastPathComponent) as \(output.lastPathComponent)")
        }
    }

    #if targetEnvironment(simulator)
    @MainActor static func documents(in folder: URL) async throws {
        let file = folder.appending(component: "Document.notum")
        let project = ProjectFolder(folder)
        let initial = Manuscript(fileURL: file)
        initial.source = "Test"
        initial.project = project
        guard await initial.save(to: file, for: .forCreating), await initial.close() else {
            fatalError("UIDocument creation failed")
        }
        let doc = Manuscript(fileURL: file)
        doc.project = project
        guard await doc.open(), doc.source == "Test" else { fatalError("UIDocument reopen failed") }
        doc.edit("Changed")
        guard await doc.save(to: file, for: .forOverwriting), !doc.dirty,
              try String(contentsOf: file, encoding: .utf8) == "Changed" else {
            fatalError("UIDocument save failed")
        }
        doc.edit("My draft")
        try "Theirs!".write(to: file, atomically: true, encoding: .utf8)
        guard !(await doc.save(to: file, for: .forOverwriting)),
              try String(contentsOf: file, encoding: .utf8) == "Theirs!",
              doc.source == "My draft", doc.dirty else {
            fatalError("UIDocument conflict lost an edit")
        }
        doc.discardChanges()
        guard await doc.close() else { fatalError("Explicit discard did not close the document") }
        print("UIDocument creation, reopen, save, conflict, discard and close passed")
    }
    #endif

    static func recovery(in scratch: URL) async throws {
        let root = scratch.appending(component: "drafts", directoryHint: .isDirectory)
        let active = DraftStore(root: root)
        let pending = UUID()
        try await active.save(id: pending, filename: "paper.notum", source: "Old")
        try await active.save(id: pending, filename: "paper.notum", source: "Recovery 📝")
        let saved = UUID()
        try await active.save(id: saved, filename: "paper.notum", source: "Saved")
        try await active.clear(id: saved)
        guard try await active.available().isEmpty else { fatalError("Offered a live draft") }
        let restarted = DraftStore(root: root)
        let drafts = try await restarted.available()
        guard drafts.count == 1, let first = drafts.first else { fatalError("Lost draft or retained a saved copy") }
        let restored = try await restarted.recover(first, into: scratch)
        guard try String(contentsOf: restored, encoding: .utf8) == "Recovery 📝",
              try await restarted.available().isEmpty else { fatalError("Draft recovery failed") }
        print("Durable recovery, same-name isolation and confirmed save cleanup passed")
    }

    static func versions(in folder: URL) throws {
        let file = folder.appending(component: "saved.notum")
        let original = Data("Alpha".utf8), edit = Data("Bravo".utf8), other = Data("Gamma".utf8)
        let version = SourceVersion()
        try version.write(original, to: file, creating: true) { try original.write(to: file) }
        do {
            try version.write(edit, to: file, creating: false) { throw CocoaError(.fileWriteNoPermission) }
            fatalError("A failed write advanced the saved version")
        } catch CocoaError.fileWriteNoPermission {}
        try version.write(edit, to: file, creating: false) { try edit.write(to: file, options: .atomic) }
        try other.write(to: file, options: .atomic)
        do {
            try version.write(original, to: file, creating: false) { fatalError("Overwrote an external change") }
            fatalError("Missed the conflicting write")
        } catch ProjectError.changed {}
        do {
            _ = try version.load(other, dirty: true)
            fatalError("Replaced a dirty buffer")
        } catch ProjectError.changed {}
        guard try Data(contentsOf: file) == other else { fatalError("External changes lost") }
        print("Write failures, conflicting edits and dirty reloads passed")
    }

    static func projects(in scratch: URL, compiler: Compiler) async throws {
        let manager = FileManager.default
        let folder = scratch.appending(component: "Test project", directoryHint: .isDirectory)
        let parts = folder.appending(component: "parts", directoryHint: .isDirectory)
        try manager.createDirectory(at: parts, withIntermediateDirectories: true)
        let file = folder.appending(component: "main.notum")
        let child = parts.appending(component: "chapter.notum")
        let link = folder.appending(component: "shortcut.notum")
        let source = "# Edited root\n\n@include(\"parts/chapter.notum\")"
        try "Original".write(to: file, atomically: true, encoding: .utf8)
        try "Cedar".write(to: child, atomically: true, encoding: .utf8)
        try manager.createSymbolicLink(at: link, withDestinationURL: child)
        let project = ProjectFolder(folder)
        do {
            try project.validate(link)
            fatalError("Opened a symlink")
        } catch ProjectError.invalidMember {}
        let choices = try project.entries(in: folder)
        guard choices.count == 2, choices.contains(where: { $0.directory }) else {
            fatalError("Unexpected project listing")
        }
        let first = try await compiler.render(source, file: file, project: project)
        guard PDFDocument(data: first)?.string?.contains("Cedar") == true else {
            fatalError("Chapter not rendered")
        }
        try "Birch".write(to: child, atomically: true, encoding: .utf8)
        let edited = try await compiler.render(source, file: file, project: project)
        guard PDFDocument(data: edited)?.string?.contains("Birch") == true else { fatalError("Stale dependency") }
        try "private".write(to: folder.appending(component: "unused.notum"), atomically: true, encoding: .utf8)
        let transfer = try await compiler.render(source, file: file, project: project, output: .project)
        #if targetEnvironment(simulator)
        let review = try TransferReview(data: transfer, filename: "test.notum-project", revision: 1)
        guard review.manifest.root == "main.notum", review.manifest.fonts?.isEmpty == false,
              review.manifest.files.count == 2,
              review.manifest.files.allSatisfy({ $0.sha256.count == 64 }) else {
            fatalError("Incomplete transfer review")
        }
        #endif
        let archive = scratch.appending(component: "test.notum-project")
        try transfer.write(to: archive)
        let imported = try await compiler.importProject(archive, into: scratch, temporary: scratch)
        let local = ProjectFolder(imported.deletingLastPathComponent())
        guard try String(contentsOf: imported, encoding: .utf8) == source,
              !manager.fileExists(atPath: local.url.appending(component: "unused.notum").path),
              try await compiler.render(source, file: imported, project: local) == edited else {
            fatalError("Transfer did not preserve the exact revision")
        }
        try "Local edits".write(to: imported, atomically: true, encoding: .utf8)
        let second = try await compiler.importProject(archive, into: scratch, temporary: scratch)
        guard second != imported, try String(contentsOf: imported, encoding: .utf8) == "Local edits" else {
            fatalError("Reimport overwrote work")
        }
        var damaged = transfer
        damaged[damaged.count - 1] ^= 1
        try damaged.write(to: archive)
        let previous = try manager.contentsOfDirectory(atPath: scratch.path).sorted()
        do {
            _ = try await compiler.importProject(archive, into: scratch, temporary: scratch)
            fatalError("Imported damaged archive")
        } catch ProjectError.diagnostic {}
        guard try manager.contentsOfDirectory(atPath: scratch.path).sorted() == previous else {
            fatalError("Failed import left a partial project")
        }
        let literal = try await compiler.render("@include(\"missing.notum\")", file: scratch.appending(component: "sample.md"))
        guard PDFDocument(data: literal)?.string?.contains("missing.notum") == true else {
            fatalError("Markdown did not retain its grammar")
        }
        print("Scoped project edits, offline transfer, reimport and Markdown passed")
    }

    static func publication(compiler: Compiler) async throws {
        let text = try String(contentsOfFile: "apps/cli/tests/fixtures/latex-journal.notum", encoding: .utf8)
        for template in Publication.templates {
            let zip = try await compiler.render(text, output: .latex(template))
            guard zip.starts(with: [0x50, 0x4B, 3, 4]), zip.range(of: Data("main.tex".utf8)) != nil else {
                fatalError("Missing LaTeX source for \(template)")
            }
        }
        let html = try await compiler.render(text, output: .html)
        let svg = try await compiler.render(text, output: .svg(1))
        let png = try await compiler.render(text, output: .png(1))
        let sheets = "First page.\n@pagebreak(A3)\nSecond page."
        for target in [Publication.allSVG, .allPNG] {
            let archive = try await compiler.render(sheets, output: target)
            guard archive.starts(with: [0x50, 0x4B, 3, 4]) else { fatalError("Missing image ZIP") }
            for page in 1...2 {
                let ext = target == .allSVG ? "svg" : "png"
                let single = try await compiler.render(sheets, output: target == .allSVG ? .svg(page) : .png(page))
                guard archive.range(of: Data("page-\(page).\(ext)".utf8) + single) != nil else {
                    fatalError("Missing page \(page) from \(target.target)")
                }
            }
        }
        let accessible = try await compiler.render(text, output: .specialized(PrintSettings(title: "Test & study")))
        guard PDFDocument(data: accessible)?.pageCount ?? 0 > 0 else { fatalError("Unreadable accessible candidate") }
        do {
            _ = try await compiler.render(text, output: .specialized(PrintSettings(kind: .a2u, title: "Test")))
            fatalError("Archive accepted a missing profile")
        } catch ProjectError.diagnostic {}
        do {
            _ = try await compiler.render(text, output: .svg(0))
            fatalError("Page zero must not be exported")
        } catch ProjectError.diagnostic {}
        guard html.range(of: Data("<math".utf8)) != nil, svg.range(of: Data("<svg".utf8)) != nil,
              png.starts(with: [0x89, 0x50, 0x4e, 0x47]) else { fatalError("Unexpected publication output") }
        print("HTML, single and all-page SVG and PNG, and \(Publication.templates.count) LaTeX ZIP exports passed")
    }
}
