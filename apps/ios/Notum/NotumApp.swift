import SwiftUI
import UniformTypeIdentifiers

@main
struct NotumApp: App {
    var body: some Scene {
        WindowGroup { WorkspaceView() }
    }
}

struct WorkspaceView: View {
    @StateObject private var workspace = Workspace()

    var body: some View {
        Group {
            if let doc = workspace.current {
                Editor(doc: doc, workspace: workspace).id(ObjectIdentifier(doc))
            } else {
                VStack(spacing: 20) {
                    Text("Notum").font(.largeTitle.bold())
                    Button("Open…") { workspace.importing = true }.buttonStyle(.borderedProminent)
                    Button("New document") { workspace.create(example: false) }
                    Button("Kitchen Sync example") { workspace.create(example: true) }
                }
            }
        }
        .tint(Palette.accent)
        .onOpenURL { workspace.open($0) }
        .task {
            // Let a file supplied by the launch scene take priority over the example.
            await Task.yield()
            workspace.start()
        }
        .fileImporter(isPresented: $workspace.importing, allowedContentTypes: [.notum]) { result in
            do { workspace.open(try result.get()) } catch { workspace.error = error.localizedDescription }
        }
        .fileExporter(isPresented: $workspace.exporting, document: workspace.output,
                      contentType: workspace.output?.type ?? .notum,
                      defaultFilename: workspace.output?.name) { result in
            if case .failure(let error) = result { workspace.error = error.localizedDescription }
            workspace.output = nil
        }
        .alert("Notum", isPresented: Binding(get: { workspace.error != nil }, set: { _ in workspace.error = nil })) {
            Button("OK") {}
        } message: { Text(workspace.error ?? "") }
    }
}

enum Mode: String, CaseIterable {
    case write = "Write", split = "Split", read = "Read"

    var shortcut: KeyEquivalent {
        switch self {
        case .write: "1"
        case .split: "2"
        case .read: "3"
        }
    }
}

struct Editor: View {
    @ObservedObject var doc: Manuscript
    @ObservedObject var workspace: Workspace
    @ObservedObject var reader: Reader
    @State var editor = EditingTools()
    @State var panel: Panel?
    @State var afterPanel: (() -> Void)?
    @State private var compiler = Compiler()
    @State var diagnostic: String?
    @State var rendering = false
    @State var words = 0
    @AppStorage("textSize") var textSize = 14
    @AppStorage("wordCount") var wordCount = true
    @AppStorage("previewDelay") var delay = 250
    @AppStorage("splitPercent") var split = 50
    @AppStorage("linkedScrolling") var linked = false
    @Environment(\.colorScheme) var scheme

    init(doc: Manuscript, workspace: Workspace) {
        self.doc = doc
        self.workspace = workspace
        reader = doc.reader
    }

    var body: some View {
        GeometryReader { geometry in
            VStack(spacing: 0) {
                header(width: geometry.size.width)
                status
                GeometryReader { pane in
                    let horizontal = pane.size.width > 610
                    let fraction = CGFloat(split) / 100
                    let layout = horizontal ? AnyLayout(HStackLayout(spacing: 0)) : AnyLayout(VStackLayout(spacing: 0))
                    layout {
                        if doc.mode != .read {
                            SourceEditor(source: Binding(get: { doc.source }, set: doc.edit),
                                         tools: editor, textSize: textSize, linked: linked && doc.mode == .split,
                                         reader: reader)
                                .accessibilityLabel("Manuscript")
                                .padding(.horizontal, 9)
                                .frame(width: horizontal && doc.mode == .split ? pane.size.width * fraction : nil,
                                       height: !horizontal && doc.mode == .split ? pane.size.height * fraction : nil)
                        }
                        if doc.mode != .write {
                            Pages(reader: reader)
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                                .overlay { if rendering && reader.count == 0 { ProgressView() } }
                        }
                    }
                }
                footer(width: geometry.size.width)
            }
            .buttonStyle(.plain)
            .foregroundStyle(scheme == .dark ? Color.primary : Palette.ink)
        }
        .sheet(item: $panel, onDismiss: {
            let action = afterPanel
            afterPanel = nil
            action?()
        }) { selected in
            Panels(editor: self, initial: selected)
        }
        .task(id: Revision(source: doc.source, delay: delay)) { [source = doc.source] in
            do {
                rendering = true
                try await Task.sleep(for: .milliseconds(delay))
                words = source.split(whereSeparator: { $0.isWhitespace }).count
                let preview = try await compiler.render(source)
                try Task.checkCancellation()
                rendering = false
                switch preview {
                case .pdf(let data):
                    diagnostic = reader.load(data) ? nil : "Unable to open the preview."
                case .error(let message):
                    diagnostic = message
                }
            } catch { /* A newer edit superseded this preview. */ }
        }
    }

    private struct Revision: Equatable {
        let source: String
        let delay: Int
    }
}
