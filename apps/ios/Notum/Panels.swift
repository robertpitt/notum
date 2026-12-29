import PDFKit
import SwiftUI
import UniformTypeIdentifiers

enum Panel: String, Identifiable, Hashable {
    case actions = "Actions", new = "New document", documents = "Documents", settings = "Settings"
    case outline = "Outline", problems = "Problems", edit = "Editing tools", insert = "Insert"
    case latex = "Export LaTeX project"
    case compare = "Compare project copies"
    case proofTeX = "Recompile a LaTeX ZIP"
    case request = "Review project outputs"
    case profiles = "Specialist PDFs"
    var id: Self { self }
}

struct Panels: View {
    let editor: Editor
    let initial: Panel
    var embedded = false
    @State private var query = ""
    @AppStorage("textSize") private var size = 14
    @AppStorage("wordCount") private var words = true
    @AppStorage("previewDelay") private var delay = 250
    @AppStorage("splitPercent") private var split = 50
    @AppStorage("linkedScrolling") private var linked = false

    var body: some View {
        NavigationStack {
            searchableList(initial)
                .navigationDestination(for: Panel.self) { panel in searchableList(panel) }
        }
        .tint(editor.accent)
    }

    private func finish(_ action: @escaping () -> Void) {
        if embedded {
            action()
            return
        }
        editor.afterPanel = action
        editor.panel = nil
    }

    @ViewBuilder private func row(_ title: String, _ icon: [[(CGFloat, CGFloat)]], _ action: @escaping () -> Void) -> some View {
        if query.isEmpty || title.localizedCaseInsensitiveContains(query) {
            Button { finish(action) } label: {
                Label { Text(title) } icon: { LineIcon(icon) }
            }
        }
    }

    @ViewBuilder private func link(_ panel: Panel, _ icon: [[(CGFloat, CGFloat)]]) -> some View {
        if query.isEmpty || panel.rawValue.localizedCaseInsensitiveContains(query) {
            NavigationLink(value: panel) {
                Label { Text(panel.rawValue) } icon: { LineIcon(icon) }
            }
        }
    }

    @ViewBuilder private func searchableList(_ panel: Panel) -> some View {
        if panel == .settings || panel == .problems || panel == .profiles || panel == .request || panel == .proofTeX || panel == .compare {
            list(panel)
        } else {
            list(panel).searchable(text: $query, prompt: "Search \(panel.rawValue.lowercased())")
        }
    }

    private func list(_ panel: Panel) -> some View {
        List {
            switch panel {
            case .actions: actions
            case .compare:
                CompareProjects(compiler: editor.compiler) { output in
                    finish { editor.workspace.export(output) }
                }
            case .proofTeX:
                TeXOptions { proof in
                    finish { editor.workspace.export(ExportFile(data: proof, type: .pdf, name: "LaTeX-proof")) }
                }
            case .request:
                OutputRequest(editor: editor) { settings in
                    finish { editor.prepareExport(.specialized(settings)) }
                }
            case .profiles:
                ProfileOptions(compiler: editor.compiler) { settings in
                    finish { editor.prepareExport(.specialized(settings)) }
                }
            case .latex:
                Section {
                    ForEach(Publication.templates, id: \.self) { template in
                        row(template, Glyph.export) { editor.prepareExport(.latex(template)) }
                    }
                } footer: {
                    Text("Notum exports an editable ZIP without running TeX. Review the warnings in main.tex and supply any required publisher files before compiling.")
                }
            case .new:
                row("New blank document", Glyph.add) { editor.workspace.create(example: false) }
                row("Notum documentation", Glyph.help) { editor.workspace.showDocumentation() }
                row("Kitchen Sync example", Glyph.documents) { editor.workspace.create(example: true) }
            case .documents:
                ForEach(editor.workspace.documents, id: \.self) { doc in
                    row(doc.title, doc === editor.doc ? Glyph.documents : Glyph.open) { editor.workspace.select(doc) }
                }
                recovery
                openActions
            case .settings: settings
            case .outline: outline
            case .problems:
                if let issue = editor.doc.draftIssue { Text(issue).textSelection(.enabled) }
                if editor.doc.conflict { Text(ProjectError.changed.localizedDescription) }
                Text(editor.diagnostic ?? "No preview errors").textSelection(.enabled)
            case .edit:
                row("Find and replace", Glyph.find) { editor.editor.find() }
                row("Undo", Glyph.undo) { editor.editor.view?.undoManager?.undo() }
                row("Redo", Glyph.redo) { editor.editor.view?.undoManager?.redo() }
                row("Bold", Glyph.insert) { editor.editor.wrap("**") }
                row("Italic", Glyph.insert) { editor.editor.wrap("*") }
            case .insert:
                row("Section", Glyph.insert) { editor.editor.view?.insertText("\n@section { Section title }\n") }
                row("Inline mathematics", Glyph.insert) { editor.editor.wrap("$") }
                row("Page break", Glyph.insert) { editor.editor.view?.insertText("\n@pagebreak\n") }
            }
        }
        .foregroundStyle(.primary)
        .onDisappear { query = "" }
        .navigationTitle(panel.rawValue)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            Button("Done") {
                if embedded { editor.workspace.documentsOpen = false }
                else { editor.panel = nil }
            }
        }
    }

    @ViewBuilder private var openActions: some View {
        row("Open…", Glyph.open) { editor.workspace.pickFile() }
        row("Open project folder…", Glyph.open) { editor.workspace.pickFile(folder: true) }
        if let project = editor.doc.project {
            row("Browse \(project.url.lastPathComponent)…", Glyph.documents) { editor.workspace.browsing = project }
            row("Refresh project", Glyph.open) { editor.doc.refresh() }
        }
    }

    @ViewBuilder private var actions: some View {
        recovery
        ForEach(Mode.allCases, id: \.self) { mode in
            row(mode.label, Glyph.documents) { editor.doc.mode = mode }
                .accessibilityAddTraits(mode == editor.doc.mode ? .isSelected : [])
        }
        link(.new, Glyph.add)
        openActions
        row("Save", Glyph.save) { editor.workspace.save(editor.doc) }
        row("Save as…", Glyph.save) {
            editor.workspace.export(ExportFile(data: Data(editor.doc.source.utf8), type: editor.doc.type, name: editor.doc.name))
        }
        link(.documents, Glyph.documents)
        row("Export PDF", Glyph.export, editor.exportPDF).disabled(!editor.canExport)
        Group {
            link(.profiles, Glyph.export)
            if editor.doc.project != nil { link(.request, Glyph.export) }
            row("Export project…", Glyph.export) { editor.prepareExport(.project) }
            row("Export HTML", Glyph.export) { editor.prepareExport(.html) }
            row("Export all SVG pages (.zip)", Glyph.export) { editor.prepareExport(.allSVG) }
            row("Export all PNG pages (.zip)", Glyph.export) { editor.prepareExport(.allPNG) }
            row("Export page \(editor.reader.page) as SVG", Glyph.export) { editor.prepareExport(.svg(editor.reader.page)) }
            row("Export page \(editor.reader.page) as PNG", Glyph.export) { editor.prepareExport(.png(editor.reader.page)) }
            link(.latex, Glyph.export)
        }.disabled(!editor.canExport)
        link(.compare, Glyph.documents)
        link(.proofTeX, Glyph.export)
        if editor.doc.mode != .read {
            link(.insert, Glyph.insert)
            link(.edit, Glyph.tools)
        }
        link(.outline, Glyph.outline)
        if editor.doc.mode != .write {
            let reader = editor.reader
            row("Previous page", Glyph.previous) { reader.go(reader.page - 1) }.disabled(reader.page <= 1)
            row("Next page", Glyph.next) { reader.go(reader.page + 1) }.disabled(reader.page >= reader.count)
            row("Zoom out", Glyph.smaller) { reader.setZoom(reader.zoom * 0.8) }.disabled(reader.zoom <= 1)
            row("Zoom in", Glyph.larger) { reader.setZoom(reader.zoom * 1.25) }
                .disabled(reader.count == 0 || reader.zoom >= 5)
            row("Fit width", Glyph.fit) { reader.setZoom(1) }.disabled(reader.count == 0)
        }
        link(.problems, Glyph.find)
        link(.settings, Glyph.tools)
        row("Close document", Glyph.close) { editor.workspace.close(editor.doc) }
        if editor.doc.dirty {
            row("Discard changes and close…", Glyph.close) { editor.confirmDiscard = true }
        }
    }

    @ViewBuilder private var recovery: some View {
        if !editor.workspace.drafts.isEmpty {
            Section("Recover unsaved drafts") {
                ForEach(editor.workspace.drafts, id: \.self) { draft in
                    row(draft.lastPathComponent + " · " + draft.deletingLastPathComponent().lastPathComponent.prefix(8),
                        Glyph.documents) { editor.workspace.recover(draft) }
                }
            }
        }
    }

    @ViewBuilder private var settings: some View {
        Section("Editor") {
            Stepper("Text size     \(size) pt", value: $size, in: 10...30)
            Button("Reset text size") { size = 14 }
            Toggle("Show word count", isOn: $words)
        }
        Section("Preview") {
            Picker("Preview delay", selection: $delay) {
                ForEach([0, 120, 250, 500, 1000], id: \.self) { Text("\($0) ms") }
            }
            Picker("Split proportions", selection: $split) {
                ForEach([40, 50, 60], id: \.self) { Text("\($0) / \(100 - $0)") }
            }
            Toggle("Link preview to source scrolling", isOn: $linked)
            Button("Fit width") { finish { editor.reader.setZoom(1) } }
        }
        Section("Keyboard shortcuts") {
            LabeledContent("Write, Split, Read", value: "⌘1, ⌘2, ⌘3")
            LabeledContent("Open", value: "⌘O")
            LabeledContent("Save", value: "⌘S")
            LabeledContent("Actions", value: "⌘K")
        }
    }

    @ViewBuilder private var outline: some View {
        if let pdf = editor.reader.view.document {
            ForEach(0..<pdf.pageCount, id: \.self) { index in
                let heading = pdf.page(at: index)?.string?.split(separator: "\n").first.map(String.init) ?? ""
                row("Page \(index + 1)   \(heading.prefix(45))", Glyph.outline) {
                    if editor.doc.mode == .write { editor.doc.mode = .split }
                    editor.reader.go(index + 1)
                }
            }
        } else { Text("No preview available") }
    }
}

private struct CompareProjects: View {
    let compiler: Compiler
    let export: (ExportFile) -> Void
    private let labels = ["Shared original", "Local version", "Incoming version"]
    @State private var files = [URL?](repeating: nil, count: 3)
    @State private var slot = 0
    @State private var selecting = false
    @State private var comparison: ProjectComparison?
    @State private var issue: String?
    @State private var job: Task<Void, Never>?

    var body: some View {
        Section {
            ForEach(labels.indices, id: \.self) { index in
                Button {
                    slot = index
                    selecting = true
                } label: {
                    LabeledContent(labels[index], value: files[index]?.lastPathComponent ?? "Choose…")
                }
            }
            Button("Compare copies") {
                issue = nil
                comparison = nil
                job = Task { @MainActor in
                    defer { job = nil }
                    do {
                        let result = try await compiler.compare(files.compactMap { $0 })
                        try Task.checkCancellation()
                        comparison = result
                    } catch { issue = error.localizedDescription }
                }
            }.disabled(files.contains(nil))
        } footer: {
            Text("Choose three .notum-project files with the same root. Include any open edits by exporting your local version first. The combined project is saved separately.")
        }
        .disabled(job != nil)
        .fileImporter(isPresented: $selecting, allowedContentTypes: [.notumProject]) { result in
            do {
                files[slot] = try result.get()
                comparison = nil
                issue = nil
            } catch { issue = error.localizedDescription }
        }
        .onDisappear { job?.cancel() }
        if let comparison {
            Section {
                Text(comparison.summary).textSelection(.enabled)
                if comparison.hasConflicts {
                    Text("Each conflict affects a whole file. Keep all one-sided changes and choose one side for every conflict.")
                    Button("Keep local conflicts and save…") { save(comparison, .local) }
                    Button("Keep incoming conflicts and save…") { save(comparison, .incoming) }
                } else {
                    Button("Save combined project…") { save(comparison, .clean) }
                }
            }.disabled(job != nil)
        }
        if job != nil { ProgressView() }
        if let issue { Text(issue).foregroundStyle(.red) }
    }

    private func save(_ review: ProjectComparison, _ choice: ProjectComparison.Choice) {
        issue = nil
        job = Task { @MainActor in
            defer { job = nil }
            do {
                let bytes = try await compiler.resolve(review, choice)
                try Task.checkCancellation()
                export(ExportFile(data: bytes, type: .notumProject, name: "Combined"))
            } catch { issue = error.localizedDescription }
        }
    }
}

private struct TeXOptions: View {
    let export: (Data) -> Void
    @State private var archive: URL?
    @State private var kit: URL?
    @State private var pickingKit = false
    @State private var selecting = false
    @State private var job: Task<Void, Never>?
    @State private var issue: String?
    @State private var pending: Data?

    private struct Report: Decodable {
        let issues, warnings: [String]
    }

    var body: some View {
        Section {
            Group {
                Button(archive?.lastPathComponent ?? "Select a LaTeX ZIP…") {
                    pending = nil
                    issue = nil
                    pickingKit = false
                    selecting = true
                }
                Button(kit?.lastPathComponent ?? "Select a local TeX kit…") {
                    pending = nil
                    issue = nil
                    pickingKit = true
                    selecting = true
                }
            }.disabled(job != nil)
            if let job {
                ProgressView("Running LaTeX on this device…")
                Button("Cancel") { job.cancel() }
            } else {
                Button("Compile and save a PDF proof…") {
                    guard let archive, let kit else { return }
                    issue = nil
                    pending = nil
                    job = Task { @MainActor in
                        defer { job = nil }
                        do {
                            let session = try OfflineTeX()
                            let proof = try await session.proof(zip: archive, kit: kit)
                            try Task.checkCancellation()
                            let report = try JSONDecoder().decode(Report.self, from: Data(session.report.utf8))
                            let warnings = report.issues + report.warnings
                            if warnings.isEmpty {
                                export(proof)
                            } else {
                                issue = warnings.joined(separator: "\n")
                                pending = proof
                            }
                        } catch {
                            if !Task.isCancelled { issue = error.localizedDescription }
                        }
                    }
                }.disabled(archive == nil || kit == nil)
            }
            if let issue { Text(issue).foregroundStyle(pending == nil ? Color.red : Color.orange) }
            if let pending {
                Button("Save proof with warnings…") { export(pending) }
            }
        } footer: {
            Text("Choose a Notum LaTeX ZIP containing main.tex with uncompressed files up to 32 MiB in total. Use a trusted private .notum-tex kit up to 96 MiB. XeTeX and BibTeX run locally. Review the result before submission.")
        }
        .onDisappear { job?.cancel() }
        .fileImporter(isPresented: $selecting, allowedContentTypes: pickingKit ? [.data] : [.zip]) { result in
            do {
                let file = try result.get()
                pending = nil
                if pickingKit { kit = file } else { archive = file }
                issue = nil
            } catch { issue = error.localizedDescription }
        }
    }
}

private struct OutputRequest: View {
    let editor: Editor
    let export: (PrintSettings) -> Void
    @State private var approved: PrintSettings?
    @State private var issue: String?

    var body: some View {
        Group {
            if let approved {
                ProfileOptions(compiler: editor.compiler, initial: approved, export: export)
                    .id(approved.approved)
            } else if let issue {
                Text(issue)
            } else {
                ProgressView()
            }
        }.task(id: editor.doc.revision) {
            approved = nil
            issue = nil
            do {
                let data = try await editor.compiler.render(editor.doc.source, file: editor.doc.fileURL,
                                                            project: editor.doc.project, output: .review)
                try Task.checkCancellation()
                approved = try PrintSettings.review(data)
            } catch {
                if !Task.isCancelled { issue = error.localizedDescription }
            }
        }
    }
}

private struct ProfileOptions: View {
    let compiler: Compiler
    let export: (PrintSettings) -> Void
    @State private var settings: PrintSettings

    init(compiler: Compiler, initial: PrintSettings = PrintSettings(), export: @escaping (PrintSettings) -> Void) {
        self.compiler = compiler
        self.export = export
        _settings = State(initialValue: initial)
    }

    @State private var selecting = false
    @State private var printer = false
    @State private var loading = false
    @State private var sourceName = ""
    @State private var printerName = ""
    @State private var issue: String?

    private var ready: Bool {
        !loading && (settings.approved != nil || !settings.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty) &&
            (settings.kind == .ua1 || !settings.rgb.isEmpty) &&
            (settings.kind != .proof || (!settings.cmyk.isEmpty && settings.bleedMM > 0 &&
                !settings.condition.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty))
    }

    var body: some View {
        Section {
            if let summary = settings.summary {
                Text(summary).textSelection(.enabled)
            } else {
                Picker("Output", selection: $settings.kind) {
                    ForEach(PrintSettings.Kind.allCases, id: \.self) { kind in Text(kind.label).tag(kind) }
                }
                TextField("Publication title", text: $settings.title)
            }
            if settings.kind != .ua1 {
                Button(sourceName.isEmpty ? "Select RGB profile…" : "RGB: " + sourceName) {
                    printer = false
                    selecting = true
                }
            }
            if settings.kind == .proof {
                Button(printerName.isEmpty ? "Select printer profile…" : "CMYK: " + printerName) {
                    printer = true
                    selecting = true
                }
                if settings.approved == nil {
                    TextField("Printing condition", text: $settings.condition)
                    LabeledContent("Bleed in mm") {
                        TextField("Bleed", value: $settings.bleedMM, format: .number)
                            .multilineTextAlignment(.trailing).keyboardType(.decimalPad)
                    }
                }
            }
            if loading { ProgressView() }
            if let issue { Text(issue).foregroundStyle(.red) }
            Button(settings.approved == nil ? "Export \(settings.kind.label)…" : "Build requested ZIP…") { export(settings) }.disabled(!ready)
        } footer: {
            if settings.approved != nil {
                Text("Review these outputs before building. This creates a local ZIP up to 64 MiB. Verify specialist PDFs independently and check any anonymous submission for identifying details.")
            } else {
                profileAdvice
            }
        }
        .disabled(loading)
        .fileImporter(isPresented: $selecting, allowedContentTypes: [
            UTType(filenameExtension: "icc") ?? .data, UTType(filenameExtension: "icm") ?? .data
        ]) { result in
            choose(result)
        }
    }

    @ViewBuilder private var profileAdvice: some View {
        switch settings.kind {
        case .ua1: Text("Check this candidate with an independent validator and a human screen reader review.")
        case .a2u: Text("Choose an approved RGB ICC file. Validate the archive, embedded fonts and Unicode mappings independently.")
        case .proof: Text("Supply the printer’s CMYK profile and your RGB profile. Artwork must already extend through the bleed. This proof still needs PDF/X-4 preflight and printer approval.")
        }
    }

    private func choose(_ result: Result<URL, Error>) {
        loading = true
        issue = nil
        Task { @MainActor in
            defer { loading = false }
            do {
                let url = try result.get()
                let data = try await compiler.colorProfile(url)
                if printer {
                    settings.cmyk = data
                    printerName = url.lastPathComponent
                } else {
                    settings.rgb = data
                    sourceName = url.lastPathComponent
                }
            } catch {
                if printer { settings.cmyk = Data(); printerName = "" }
                else { settings.rgb = Data(); sourceName = "" }
                issue = error.localizedDescription
            }
        }
    }
}
