import SwiftUI
import UniformTypeIdentifiers

extension Mode {
    var shortcut: KeyEquivalent {
        switch self {
        case .write: "1"
        case .split: "2"
        case .read: "3"
        }
    }
}

extension UTType {
    static let notum = UTType(exportedAs: "dev.notum.manuscript", conformingTo: .plainText)
    static let notumProject = UTType(exportedAs: "dev.notum.project", conformingTo: .data)
    static let markdownSource = UTType(importedAs: "net.daringfireball.markdown", conformingTo: .plainText)
}

// UIDocument coordinates writes and autosaves, including edits made through Files.
final class Manuscript: UIDocument, ObservableObject {
    @Published var source = "" { didSet { refresh() } }
    @Published var dirty = false
    @Published var mode = Mode.write
    @Published private(set) var revision: UInt64 = 0
    @Published var project: ProjectFolder? { didSet { version.setProject(project); refresh() } }
    @Published private(set) var conflict = false
    @Published private(set) var draftIssue: String?
    private let version = SourceVersion()
    private let checkpointID = UUID()
    private lazy var checkpointName = name
    private var pending: Task<Void, Never>?
    @MainActor lazy var reader = Reader()
    var name: String { fileURL.lastPathComponent }
    var title: String { project == nil ? name : fileURL.deletingLastPathComponent().lastPathComponent + " / " + name }
    var type: UTType { fileURL.isMarkdown ? .markdownSource : .notum }
    var scopedURL: URL?

    func refresh() { revision &+= 1 }

    override func load(fromContents contents: Any, ofType typeName: String?) throws {
        guard let data = contents as? Data else { throw ProjectError.invalidSource }
        do {
            source = try version.load(data, dirty: dirty)
        } catch {
            if dirty { conflict = true }
            throw error
        }
        conflict = false
        dirty = false
    }

    override func contents(forType typeName: String) throws -> Any {
        guard !conflict, !documentState.contains(.inConflict) else { throw ProjectError.changed }
        guard source.utf8.count <= SourceVersion.limit else { throw ProjectError.invalidSource }
        return Data(source.utf8)
    }

    // UIDocument coordinates this callback for manual saves, autosave and close.
    // Keep UIKit's safe replacement and check the actual bytes before it starts.
    override func writeContents(_ contents: Any, andAttributes attributes: [AnyHashable: Any]?,
                                safelyTo url: URL, for operation: UIDocument.SaveOperation) throws {
        guard let data = contents as? Data else { throw ProjectError.invalidSource }
        do {
            try version.write(data, to: url, creating: operation == .forCreating) {
                try super.writeContents(contents, andAttributes: attributes, safelyTo: url, for: operation)
            }
        } catch ProjectError.changed {
            Task { @MainActor in self.conflict = true }
            throw ProjectError.changed
        }
    }

    func edit(_ text: String) {
        source = text
        dirty = true
        updateChangeCount(.done)
        checkpoint()
    }

    func checkpoint(immediate: Bool = false) {
        guard dirty else { return }
        pending?.cancel()
        pending = Task { @MainActor [weak self, checkpointID, checkpointName, source] in
            do {
                if !immediate { try await Task.sleep(for: .milliseconds(300)) }
                try await DraftStore.shared.save(id: checkpointID, filename: checkpointName, source: source)
                self?.draftIssue = nil
            } catch is CancellationError {} catch {
                self?.draftIssue = "Could not save a recovery copy. " + error.localizedDescription
            }
        }
    }

    private func clearCheckpoint() {
        pending?.cancel()
        pending = Task { @MainActor [weak self, checkpointID] in
            do {
                try await DraftStore.shared.clear(id: checkpointID)
                self?.draftIssue = nil
            } catch { self?.draftIssue = error.localizedDescription }
        }
    }

    func discardChanges() {
        updateChangeCount(.cleared)
        dirty = false
        clearCheckpoint()
    }

    override func updateChangeCount(withToken changeCountToken: Any, for saveOperation: UIDocument.SaveOperation) {
        super.updateChangeCount(withToken: changeCountToken, for: saveOperation)
        dirty = hasUnsavedChanges
        if !dirty { clearCheckpoint() }
    }

    deinit { scopedURL?.stopAccessingSecurityScopedResource() }
}

struct ExportFile: FileDocument {
    static var readableContentTypes: [UTType] { [.notum, .markdownSource, .notumProject, .pdf, .html, .svg, .png, .zip] }
    let data: Data
    let type: UTType
    let name: String

    init(data: Data, type: UTType, name: String) {
        self.data = data
        self.type = type
        self.name = name
    }

    init(configuration: ReadConfiguration) throws { throw CocoaError(.fileReadUnsupportedScheme) }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}

@MainActor
final class Workspace: ObservableObject {
    @Published var documents: [Manuscript] = []
    @Published var documentsOpen = false
    @Published var current: Manuscript?
    @Published var error: String?
    @Published var importing = false
    @Published private(set) var pickingFolder = false
    @Published var browsing: ProjectFolder?
    @Published var drafts: [URL] = []
    @Published var exporting = false
    @Published var output: ExportFile?
    @Published var notice: String?
    private var noticeTask: Task<Void, Never>?
    private var opening = Set<URL>()

    private var started = false

    func start() {
        guard !started else { return }
        started = true
        Task {
            do { drafts = try await DraftStore.shared.available() }
            catch { self.error = error.localizedDescription }
        }
        guard current == nil, opening.isEmpty, error == nil else { return }
        showDocumentation()
    }

    // Keep each release's editable copy separate from the user's own manuscripts.
    func showDocumentation() {
        guard let resource = Bundle.main.url(forResource: "documentation", withExtension: "notum"),
              let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String else {
            error = "The Notum handbook is missing from this installation."
            return
        }
        let folder = URL.documentsDirectory.appending(path: "Notum " + version, directoryHint: .isDirectory)
        let url = folder.appending(path: resource.lastPathComponent)
        do {
            if !FileManager.default.fileExists(atPath: url.path) {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                try Data(contentsOf: resource).write(to: url, options: .withoutOverwriting)
            }
            open(url)
        } catch { self.error = error.localizedDescription }
    }

    func select(_ doc: Manuscript) {
        notice = nil
        current = doc
    }

    func recover(_ draft: URL) {
        Task {
            do {
                let file = try await DraftStore.shared.recover(draft)
                drafts.removeAll { $0 == draft }
                open(file)
            } catch { self.error = error.localizedDescription }
        }
    }

    func pickFile(folder: Bool = false) {
        pickingFolder = folder
        importing = true
    }

    func open(_ url: URL, in project: ProjectFolder? = nil) {
        if url.isFileURL, project == nil, url.pathExtension == "notum-project" {
            importProject(url)
            return
        }
        guard url.isFileURL, url.isManuscript else {
            error = ProjectError.invalidSource.localizedDescription
            return
        }
        if let project {
            do { try project.validate(url) } catch { self.error = error.localizedDescription; return }
        }
        if let doc = documents.first(where: { $0.fileURL.standardizedFileURL == url.standardizedFileURL }) {
            if let project { doc.project = project }
            select(doc)
            return
        }
        guard opening.insert(url).inserted else { return }
        let doc = Manuscript(fileURL: url)
        doc.project = project
        if project == nil && url.startAccessingSecurityScopedResource() { doc.scopedURL = url }
        Task { @MainActor in
            let success = await doc.open()
            self.opening.remove(url)
            guard success else {
                self.error = "Could not open \(url.lastPathComponent). \(ProjectError.invalidSource.localizedDescription)"
                return
            }
            doc.mode = .read
            self.documents.append(doc)
            self.select(doc)
        }
    }

    private func importProject(_ url: URL) {
        guard opening.insert(url).inserted else { return }
        Task {
            defer { opening.remove(url) }
            do {
                let file = try await Compiler().importProject(url)
                open(file, in: ProjectFolder(file.deletingLastPathComponent()))
            } catch { self.error = error.localizedDescription }
        }
    }

    func canPublish(_ doc: Manuscript) -> Bool {
        guard doc.project != nil else { return true }
        let root = doc.fileURL.deletingLastPathComponent().pathComponents
        if let pending = documents.first(where: {
            $0 !== doc && ($0.dirty || $0.conflict) && $0.fileURL.pathComponents.starts(with: root)
        }) {
            error = "Save or resolve \(pending.name) before exporting the project."
            return false
        }
        return true
    }

    func create(example: Bool) {
        let folder = URL.documentsDirectory
        let base = example ? "Kitchen Sync" : "Untitled"
        var url = folder.appending(path: base + ".notum")
        var number = 2
        while FileManager.default.fileExists(atPath: url.path) || opening.contains(url) {
            url = folder.appending(path: "\(base) \(number).notum")
            number += 1
        }
        let doc = Manuscript(fileURL: url)
        if example {
            guard let sample = Bundle.main.url(forResource: "kitchen-sync", withExtension: "notum"),
                  let text = try? String(contentsOf: sample, encoding: .utf8) else {
                error = "Kitchen Sync could not be loaded."
                return
            }
            doc.source = text
            doc.mode = .read
        }
        opening.insert(url)
        Task { @MainActor in
            let success = await doc.save(to: url, for: .forCreating)
            self.opening.remove(url)
            guard success else { self.error = "Could not create \(doc.name)."; return }
            self.documents.append(doc)
            self.select(doc)
        }
    }

    func save(_ doc: Manuscript) {
        guard !doc.conflict, !doc.documentState.contains(.inConflict) else {
            error = ProjectError.changed.localizedDescription
            return
        }
        Task { @MainActor in
            let success = await doc.save(to: doc.fileURL, for: .forOverwriting)
            guard success else { self.error = "Could not save \(doc.name). Try Save as."; return }
            guard self.current === doc else { return }
            self.noticeTask?.cancel()
            self.notice = "Saved \(doc.name)"
            self.noticeTask = Task {
                try? await Task.sleep(for: .seconds(2))
                if !Task.isCancelled { self.notice = nil }
            }
        }
    }

    func export(_ file: ExportFile) {
        output = file
        exporting = true
    }

    func close(_ doc: Manuscript) {
        Task { @MainActor in
            let success = await doc.close()
            guard success else { self.error = "Could not save changes. The document remains open."; return }
            self.documents.removeAll { $0 === doc }
            if self.current === doc {
                self.notice = nil
                self.current = self.documents.last
            }
        }
    }
}

// Only used to present the manifest of a freshly built transfer. Rust owns
// encoding, validation and all parsing of incoming packages.
struct TransferReview: Identifiable {
    struct Manifest: Decodable {
        struct Entry: Decodable {
            let path: String
            let size: Int64
            let sha256: String
        }
        let root: String
        let files: [Entry]
        let fonts: String?
    }

    let id = UUID()
    let file: ExportFile
    let revision: UInt64
    let manifest: Manifest

    init(data: Data, filename: String, revision: UInt64) throws {
        guard data.count >= 4 else { throw ProjectError.invalidSource }
        let length = data.withUnsafeBytes { Int(UInt32(littleEndian: $0.loadUnaligned(as: UInt32.self))) }
        guard length <= data.count - 4 else { throw ProjectError.invalidSource }
        manifest = try JSONDecoder().decode(Manifest.self, from: data[4..<(length + 4)])
        file = ExportFile(data: data, type: .notumProject, name: filename)
        self.revision = revision
    }
}
