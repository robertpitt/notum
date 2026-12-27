import PDFKit
import SwiftUI

enum Panel: String, Identifiable, Hashable {
    case actions = "Actions", new = "New document", documents = "Documents", settings = "Settings"
    case outline = "Outline", problems = "Problems", edit = "Editing tools", insert = "Insert"
    var id: Self { self }
}

struct Panels: View {
    let editor: Editor
    let initial: Panel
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
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
    }

    private func finish(_ action: @escaping () -> Void) {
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
        if panel == .settings || panel == .problems {
            list(panel)
        } else {
            list(panel).searchable(text: $query, prompt: "Search \(panel.rawValue.lowercased())")
        }
    }

    private func list(_ panel: Panel) -> some View {
        List {
            switch panel {
            case .actions: actions
            case .new:
                row("New blank document", Glyph.add) { editor.workspace.create(example: false) }
                row("Kitchen Sync example", Glyph.documents) { editor.workspace.create(example: true) }
            case .documents:
                ForEach(editor.workspace.documents, id: \.self) { doc in
                    row(doc.name, doc === editor.doc ? Glyph.documents : Glyph.open) { editor.workspace.select(doc) }
                }
                row("Open…", Glyph.open) { editor.workspace.importing = true }
            case .settings: settings
            case .outline: outline
            case .problems:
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
        .toolbar { Button("Done") { editor.panel = nil } }
    }

    @ViewBuilder private var actions: some View {
        link(.new, Glyph.add)
        row("Open…", Glyph.open) { editor.workspace.importing = true }
        row("Save", Glyph.save) { editor.workspace.save(editor.doc) }
        row("Save as…", Glyph.save) {
            editor.workspace.export(ExportFile(data: Data(editor.doc.source.utf8), type: .notum, name: editor.doc.name))
        }
        link(.documents, Glyph.documents)
        row("Export PDF", Glyph.export, editor.exportPDF).disabled(!editor.canExport)
        if editor.doc.mode != .read {
            link(.insert, Glyph.insert)
            link(.edit, Glyph.tools)
        }
        link(.outline, Glyph.outline)
        link(.problems, Glyph.find)
        link(.settings, Glyph.tools)
        row("Close document", Glyph.close) { editor.workspace.close(editor.doc) }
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
