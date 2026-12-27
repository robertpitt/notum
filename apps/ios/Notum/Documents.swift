import SwiftUI
import UniformTypeIdentifiers

extension UTType {
    static let notum = UTType(exportedAs: "dev.notum.manuscript", conformingTo: .plainText)
}

// UIDocument coordinates writes and autosaves, including edits made through Files.
final class Manuscript: UIDocument, ObservableObject {
    @Published var source = ""
    @Published var dirty = false
    @Published var mode = Mode.write
    @MainActor lazy var reader = Reader()
    var name: String { fileURL.lastPathComponent }
    var scopedURL: URL?

    override func load(fromContents contents: Any, ofType typeName: String?) throws {
        guard let data = contents as? Data, data.count <= 16 << 20,
              let text = String(data: data, encoding: .utf8) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        source = text
        dirty = false
    }

    override func contents(forType typeName: String) throws -> Any {
        guard source.utf8.count <= 16 << 20 else { throw CocoaError(.fileWriteUnknown) }
        return Data(source.utf8)
    }

    func edit(_ text: String) {
        source = text
        dirty = true
        updateChangeCount(.done)
    }

    override func updateChangeCount(withToken changeCountToken: Any, for saveOperation: UIDocument.SaveOperation) {
        super.updateChangeCount(withToken: changeCountToken, for: saveOperation)
        dirty = hasUnsavedChanges
    }

    deinit { scopedURL?.stopAccessingSecurityScopedResource() }
}

struct ExportFile: FileDocument {
    static var readableContentTypes: [UTType] { [.notum, .pdf] }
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
    @Published var current: Manuscript?
    @Published var error: String?
    @Published var importing = false
    @Published var exporting = false
    @Published var output: ExportFile?
    @Published var notice: String?
    private var noticeTask: Task<Void, Never>?
    private var opening = Set<URL>()

    private var started = false

    func start() {
        guard !started else { return }
        started = true
        guard current == nil, opening.isEmpty, error == nil else { return }
        let sample = URL.documentsDirectory.appending(path: "Kitchen Sync.notum")
        if FileManager.default.fileExists(atPath: sample.path) {
            open(sample)
        } else {
            create(example: true)
        }
    }

    func select(_ doc: Manuscript) {
        notice = nil
        current = doc
    }

    func open(_ url: URL) {
        if let doc = documents.first(where: { $0.fileURL.standardizedFileURL == url.standardizedFileURL }) {
            select(doc)
            return
        }
        guard opening.insert(url).inserted else { return }
        let doc = Manuscript(fileURL: url)
        if url.startAccessingSecurityScopedResource() { doc.scopedURL = url }
        Task { @MainActor in
            let success = await doc.open()
            self.opening.remove(url)
            guard success else {
                self.error = "Could not open \(url.lastPathComponent). Choose a UTF-8 Notum file up to 16 MiB."
                return
            }
            doc.mode = .read
            self.documents.append(doc)
            self.select(doc)
        }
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
        guard !doc.documentState.contains(.inConflict) else {
            error = "The file changed elsewhere. Save a copy to keep your edits."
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
