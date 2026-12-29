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
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        Group {
            if let doc = workspace.current {
                Editor(doc: doc, workspace: workspace).id(ObjectIdentifier(doc))
            } else {
                VStack(spacing: 20) {
                    Text("Notum").font(.largeTitle.bold())
                    Button("Open…") { workspace.pickFile() }.buttonStyle(.borderedProminent)
                    Button("Open project folder…") { workspace.pickFile(folder: true) }
                    Button("New document") { workspace.create(example: false) }
                    Button("Notum documentation") { workspace.showDocumentation() }
                    Button("Kitchen Sync example") { workspace.create(example: true) }
                    ForEach(workspace.drafts, id: \.self) { draft in
                        Button("Recover \(draft.lastPathComponent)") { workspace.recover(draft) }
                    }
                }
            }
        }
        .tint(Palette.accent)
        .onOpenURL { workspace.open($0) }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { workspace.current?.refresh() }
            else { for doc in workspace.documents { doc.checkpoint(immediate: true) } }
        }
        .task {
            // Let a file supplied by the launch scene take priority over the handbook.
            await Task.yield()
            workspace.start()
        }
        .fileImporter(isPresented: $workspace.importing,
                      allowedContentTypes: workspace.pickingFolder ? [.folder] : [.notum, .markdownSource, .notumProject]) { result in
            do {
                let url = try result.get()
                if workspace.pickingFolder { workspace.browsing = ProjectFolder(url) }
                else { workspace.open(url) }
            } catch { workspace.error = error.localizedDescription }
        }
        .sheet(item: $workspace.browsing) { project in
            NavigationStack {
                ProjectListing(project: project, folder: project.url, workspace: workspace)
                    .navigationDestination(for: URL.self) { folder in
                        ProjectListing(project: project, folder: folder, workspace: workspace)
                    }
            }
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

struct ProjectListing: View {
    let project: ProjectFolder
    let folder: URL
    let workspace: Workspace
    @State private var entries: [ProjectFolder.Entry]?
    @State private var issue: String?

    var body: some View {
        Group {
            if let issue {
                ContentUnavailableView("Cannot open project", systemImage: "folder.badge.questionmark",
                                       description: Text(issue))
            } else if let entries {
                List {
                    Section {
                        ForEach(entries) { entry in
                            if entry.directory {
                                NavigationLink(value: entry.id) {
                                    Label(entry.id.lastPathComponent, systemImage: "folder")
                                }
                            } else {
                                Button {
                                    workspace.browsing = nil
                                    workspace.open(entry.id, in: project)
                                } label: {
                                    Label(entry.id.lastPathComponent, systemImage: "doc.text")
                                }
                            }
                        }
                    } footer: {
                        Text(entries.isEmpty ? "No manuscripts in this folder." :
                             "Choose a manuscript. Its own folder supplies includes, artwork, data and references.")
                    }
                }
            } else { ProgressView() }
        }
        .navigationTitle(folder.lastPathComponent)
        .toolbar { Button("Cancel") { workspace.browsing = nil } }
        .task(id: folder) {
            do {
                entries = try await Task.detached(priority: .userInitiated) { [project, folder] in
                    try project.entries(in: folder)
                }.value
            } catch { issue = error.localizedDescription }
        }
    }
}

struct Editor: View {
    @ObservedObject var doc: Manuscript
    @ObservedObject var workspace: Workspace
    @ObservedObject var reader: Reader
    @State var editor = EditingTools()
    @ScaledMetric(relativeTo: .body) var labelSize: CGFloat = 14
    @State var panel: Panel?
    @State var afterPanel: (() -> Void)?
    @State var compiler = Compiler()
    @State var previewRevision: UInt64?
    @State var preparingExport = false
    @State var review: TransferReview?
    @State var approvedTransfer: TransferReview?
    @State var confirmDiscard = false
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

    private func layout(in size: CGSize) -> NotumLayout {
        // GeometryReader already excludes system chrome and a docked keyboard.
        let track = CGFloat(Mode.allCases.count + 1) * TouchMetrics.spacing
        let switchWidth = Mode.allCases.reduce(track) { $0 + segmentWidth($1) }
        return notum_layout(Float(size.width), Float(size.height), Float(labelSize / 14), Float(switchWidth),
                            doc.mode.rawValue, Float(split) / 100, workspace.documentsOpen)
    }

    private func panes(_ plan: NotumLayout) -> some View {
        // Keep both native views mounted when a resize changes the split axis.
        let layout = plan.horizontal ? AnyLayout(HStackLayout(spacing: 0)) : AnyLayout(VStackLayout(spacing: 0))
        return layout {
            if doc.mode != .read {
                SourceEditor(source: Binding(get: { doc.source }, set: doc.edit),
                             tools: editor, textSize: textSize, linked: linked && doc.mode == .split,
                             reader: reader)
                    .accessibilityLabel("Manuscript")
                    .padding(.horizontal, 9)
                    .frame(width: CGFloat(plan.source_width), height: CGFloat(plan.source_height))
                    .clipped()
            }
            if doc.mode != .write {
                GeometryReader { preview in
                    let dock = reader.count > 0 && preview.size.height >= 128
                    Pages(reader: reader, dock: dock)
                        .frame(width: preview.size.width, height: preview.size.height)
                        .overlay { if rendering && reader.count == 0 { ProgressView() } }
                        .overlay(alignment: .bottom) {
                            if dock { readingDock(width: preview.size.width) }
                        }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    var body: some View {
        GeometryReader { geometry in
            let plan = layout(in: geometry.size)
            VStack(spacing: 0) {
                header(plan)
                status(plan)
                HStack(spacing: 0) {
                    if plan.sidebar_width > 0 {
                        Panels(editor: self, initial: .documents, embedded: true)
                            .frame(width: CGFloat(plan.sidebar_width))
                            .overlay(alignment: .trailing) { Divider() }
                    }
                    panes(plan)
                }
                if plan.editing { footer(plan) }
            }
            .buttonStyle(.plain)
            .foregroundStyle(scheme == .dark ? Color.primary : Palette.ink)
            .sheet(item: $panel, onDismiss: {
                let action = afterPanel
                afterPanel = nil
                action?()
            }) { selected in
                Panels(editor: self, initial: selected)
                    .presentationDetents([.large])
                    .presentationDragIndicator(plan.sheet ? .visible : .hidden)
                    .presentationCompactAdaptation(plan.sheet ? .sheet : .automatic)
            }
        }
        .sheet(item: $review, onDismiss: {
            guard let transfer = approvedTransfer else { return }
            approvedTransfer = nil
            guard workspace.current === doc, doc.revision == transfer.revision,
                  canExport, workspace.canPublish(doc) else {
                workspace.error = "The project changed. Review a fresh export."
                return
            }
            workspace.export(transfer.file)
        }) { transfer in
            NavigationStack {
                List {
                    Section {
                        LabeledContent("Manuscript", value: transfer.manifest.root)
                        ForEach(transfer.manifest.files, id: \.path) { entry in
                            DisclosureGroup {
                                Text("SHA-256 " + entry.sha256)
                                    .font(.caption.monospaced()).textSelection(.enabled)
                            } label: {
                                LabeledContent(entry.path, value: entry.size.formatted(.byteCount(style: .file)))
                            }
                        }
                        if let fonts = transfer.manifest.fonts {
                            DisclosureGroup("Bundled fonts") {
                                Text(fonts).font(.caption.monospaced()).textSelection(.enabled)
                            }
                        }
                    } footer: {
                        Text("This copy contains your current source and the files it used. Share only content you have permission to distribute. Other files and edit history stay here.")
                    }
                }
                .navigationTitle("Review project")
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { review = nil } }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Export…") { approvedTransfer = transfer; review = nil }
                    }
                }
            }
        }
        .confirmationDialog("Discard unsaved changes to \(doc.name)?", isPresented: $confirmDiscard,
                            titleVisibility: .visible) {
            Button("Discard edits and close", role: .destructive) {
                doc.discardChanges()
                workspace.close(doc)
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("This deletes the local recovery copy. Use Save as first to keep your changes.")
        }
        .task(id: Revision(number: doc.revision, delay: delay)) { [source = doc.source, revision = doc.revision] in
            do {
                rendering = true
                try await Task.sleep(for: .milliseconds(delay))
                words = source.split(whereSeparator: { $0.isWhitespace }).count
                let data = try await compiler.render(source, file: doc.fileURL, project: doc.project)
                try Task.checkCancellation()
                guard doc.revision == revision else { return }
                rendering = false
                diagnostic = reader.load(data) ? nil : "Unable to open the preview."
                previewRevision = diagnostic == nil ? revision : nil
            } catch {
                guard !Task.isCancelled, doc.revision == revision else { return }
                rendering = false
                diagnostic = error.localizedDescription
            }
        }
    }

    private struct Revision: Equatable {
        let number: UInt64
        let delay: Int
    }
}
