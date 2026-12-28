// Built into the simulator smoke executable only. No production app entry point.
import Foundation
import PDFKit

@MainActor
enum MobileQualification {
    private static func check(_ ok: Bool, _ reason: String) throws {
        if !ok { throw ProjectError.diagnostic(reason) }
    }

    static func run(_ args: [String]) async throws {
        guard args.count == 5 else {
            throw ProjectError.diagnostic("Expected workflow, archive, new output directory, RGB ICC and CMYK ICC.")
        }
        let workflow = args[0]
        let input = URL(fileURLWithPath: args[1])
        let output = URL(fileURLWithPath: args[2], isDirectory: true)
        let manager = FileManager.default
        let compiler = Compiler()
        if workflow == "recover" {
            let pending = DraftStore(root: output.appending(component: "recovery"))
            let drafts = try await pending.available()
            try check(drafts.count == 1, "Lost the isolated recovery checkpoint")
            let restored = try await pending.recover(drafts[0], into: output)
            let restoredText = try String(contentsOf: restored, encoding: .utf8)
            try check(restoredText.hasSuffix("Local revision Δ"), "Lost local edits on restart")
            try check(try await pending.available().isEmpty, "Duplicate recovery after restart")
            try manager.removeItem(at: restored.deletingLastPathComponent())
            try manager.removeItem(at: output.appending(component: "recovery"))
            return
        }

        try manager.createDirectory(at: output, withIntermediateDirectories: false)
        let file = try await compiler.importProject(input, into: output, temporary: output)
        let folder = ProjectFolder(file.deletingLastPathComponent())
        defer { try? manager.removeItem(at: folder.url) }
        let stem = file.deletingPathExtension().lastPathComponent
        let doc = Manuscript(fileURL: file)
        doc.project = folder
        try check(await doc.open(), "Could not reopen the transferred manuscript")
        let source = doc.source

        func emit(_ format: Publication, _ name: String) async throws -> Data {
            let data = try await compiler.render(source, file: file, project: folder, output: format)
            try data.write(to: output.appending(component: name), options: .withoutOverwriting)
            return data
        }
        let package = try await emit(.project, stem + ".notum-project")
        let pdf = try await emit(.pdf, stem + ".pdf")
        _ = try await emit(.html, stem + ".html")
        if workflow == "exchange" {
            let method = try String(contentsOf: folder.url.appending(component: "method.notum"), encoding: .utf8)
            try check(source.contains("Mobile citation [@Jones]") && method.contains("of [@Jones]"),
                      "The received revision is missing an edit")
            try check(try Data(contentsOf: input) == package, "Reopening changed project bytes")
            let second = try await compiler.importProject(input, into: output, temporary: output)
            try check(second != file, "Incoming project replaced the open generation")
            try manager.removeItem(at: second.deletingLastPathComponent())
        } else {
            guard let proof = PDFDocument(data: pdf), proof.pageCount > 0 else {
                throw ProjectError.diagnostic("No readable PDF pages")
            }
            let title = workflow == "portable" ? "A clock for the sampling bench" : "Study & test <2026> / " + workflow
            var settings = PrintSettings(title: title, condition: "Generic CMYK test")
            settings.rgb = try await compiler.colorProfile(URL(fileURLWithPath: args[3]))
            settings.cmyk = try await compiler.colorProfile(URL(fileURLWithPath: args[4]))
            for kind in PrintSettings.Kind.allCases {
                settings.kind = kind
                _ = try await emit(.specialized(settings), stem + "." + kind.rawValue + ".pdf")
            }
            for page in 1...proof.pageCount {
                _ = try await emit(.svg(page), "notum-\(page).svg")
                _ = try await emit(.png(page), "\(stem)-\(page).png")
            }
            if workflow == "portable" {
                _ = try await emit(.latex("article"), "article.zip")
                let request = try await compiler.render(source, file: file, project: folder, output: .review)
                var reviewed = try PrintSettings.review(request)
                do {
                    _ = try await compiler.render(source, file: file, project: folder, output: .specialized(reviewed))
                    throw ProjectError.diagnostic("Allowed missing ICC profiles")
                } catch where error.localizedDescription.contains("RGB ICC") {}
                reviewed.rgb = settings.rgb
                reviewed.cmyk = settings.cmyk
                _ = try await emit(.specialized(reviewed), "requested.zip")
                try Data(#"{"share":true,"version":1,"formats":["pdf"]}"#.utf8)
                    .write(to: file.appendingPathExtension("settings.json"), options: .atomic)
                do {
                    _ = try await compiler.render(source, file: file, project: folder, output: .specialized(reviewed))
                    throw ProjectError.diagnostic("Allowed stale settings")
                } catch where error.localizedDescription.contains("settings changed") {}
            }
            if workflow == "paper" {
                for template in Publication.templates {
                    _ = try await emit(.latex(template), template + ".zip")
                }
                try await revise(doc, folder, compiler, pdf, output)
            }
        }
        try check(await doc.close(), "Could not close the imported document")
    }

    private static func save(_ source: String, in doc: Manuscript) async throws {
        doc.edit(source)
        try check(await doc.save(to: doc.fileURL, for: .forOverwriting) && !doc.dirty,
                  "A coordinated save failed")
    }

    private static func revise(_ doc: Manuscript, _ folder: ProjectFolder, _ compiler: Compiler,
                               _ original: Data, _ output: URL) async throws {
        let method = Manuscript(fileURL: folder.url.appending(component: "method.notum"))
        method.project = folder
        try check(await method.open(), "Could not open the included chapter")
        let source = doc.source
        let chapter = method.source
        let edit = source.replacingOccurrences(of: "Compare the columns",
                                              with: "Mobile citation [@Jones]. Compare the columns")
        let revision = chapter.replacingOccurrences(of: "[@Smith_2020, p. 3]", with: "[@Jones]")
        try check(edit != source && revision != chapter, "The paper fixture needs new edit anchors")
        // Isolate one-sided and overlapping edits before writing the combined
        // revision. All test inputs are disposable app-owned transfers.
        let base = output.appending(component: "main.notum-project")
        let left = folder.url.appending(component: "local.notum-project")
        let right = folder.url.appending(component: "incoming.notum-project")
        let localOnly = try await compiler.render(edit, file: doc.fileURL, project: folder, output: .project)
        let alternative = source.replacingOccurrences(of: "Compare the columns", with: "Inspect the columns")
        let different = try await compiler.render(alternative, file: doc.fileURL, project: folder, output: .project)
        try localOnly.write(to: left, options: .withoutOverwriting)
        try different.write(to: right, options: .withoutOverwriting)
        let conflict = try await compiler.compare([base, left, right])
        try check(conflict.hasConflicts && conflict.summary.contains("main.notum"), "Conflict not detected")
        do {
            _ = try await compiler.resolve(conflict, .clean)
            throw ProjectError.invalidMember
        } catch ProjectError.diagnostic {}
        try await save(revision, in: method)
        let incoming = try await compiler.render(source, file: doc.fileURL, project: folder, output: .project)
        try incoming.write(to: right, options: .atomic)
        try check(try await compiler.resolve(conflict, .local) == localOnly, "Local choice changed")
        try check(try await compiler.resolve(conflict, .incoming) == different, "Incoming choice changed")
        let combined = try await compiler.compare([base, left, right])
        try check(!combined.hasConflicts, "Disjoint edits should combine")
        try await save(edit, in: doc)
        func render(_ format: Publication) async throws -> Data {
            try await compiler.render(doc.source, file: doc.fileURL, project: folder, output: format)
        }
        let proof = try await render(.pdf)
        try check(proof != original, "The edited publication did not change")
        try proof.write(to: output.appending(component: "edited.pdf"), options: .withoutOverwriting)
        let edited = try await render(.project)
        try check(try await compiler.resolve(combined, .clean) == edited, "Comparison lost an edit")
        try edited.write(to: output.appending(component: "edited.notum-project"), options: .withoutOverwriting)
        try await save("@include(\"missing.notum\")", in: method)
        for format in [Publication.pdf, .project] {
            do {
                _ = try await render(format)
                throw ProjectError.invalidMember
            } catch ProjectError.diagnostic {}
        }
        try await save(revision, in: method)
        try check(try await render(.pdf) == proof, "Repair did not restore the edited proof")
        try await save(chapter, in: method)
        try check(await method.close(), "Could not close the included chapter")
        try await save(source, in: doc)
        try check(try await render(.pdf) == original, "Undo did not restore the original proof")

        let local = source + "\n\nLocal revision Δ"
        doc.edit(local)
        let store = DraftStore(root: output.appending(component: "recovery"))
        try await store.save(id: UUID(), filename: doc.name, source: doc.source)
        try edit.write(to: doc.fileURL, atomically: true, encoding: .utf8)
        try check(!(await doc.save(to: doc.fileURL, for: .forOverwriting)), "Overwrote a competing edit")
        try check(try String(contentsOf: doc.fileURL, encoding: .utf8) == edit && doc.source == local,
                  "Conflict lost an edit")
        doc.discardChanges()
    }
}
