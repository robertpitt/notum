import Foundation

struct PrintSettings: Equatable {
    enum Kind: String, CaseIterable {
        case ua1, a2u, proof
        var label: String {
            switch self {
            case .ua1: "PDF/UA-1"
            case .a2u: "PDF/A-2u"
            case .proof: "Press proof"
            }
        }
    }
    var kind: Kind = .ua1
    var title = ""
    var condition = ""
    var bleedMM: Double = 3
    var rgb = Data()
    var cmyk = Data()
    var approved: String?
    var summary: String?

    // This is the validated, canonical JSON from the bridge. Keep the exact
    // request so replay can reject any change while the sheet is open.
    static func review(_ data: Data) throws -> Self {
        struct Request: Decodable {
            let formats: [String]
            let title, condition, template, rgb_sha256, printer_sha256: String?
            let bleed_mm: Double?
            let split, anonymous: Bool
        }
        let request = try JSONDecoder().decode(Request.self, from: data)
        var lines = [request.formats.joined(separator: ", ")]
        if let title = request.title { lines.append("Title: " + title) }
        if request.formats.contains(where: { $0.hasPrefix("latex") }) {
            lines.append("LaTeX: " + (request.template ?? "article"))
            if request.split { lines.append("Split source files") }
            if request.anonymous { lines.append("Anonymous submission") }
        }
        if let condition = request.condition, let mm = request.bleed_mm {
            lines.append("Printer: \(condition) · \(mm) mm bleed")
        }
        if let digest = request.rgb_sha256 { lines.append("RGB SHA-256: " + digest) }
        if let digest = request.printer_sha256 { lines.append("Printer SHA-256: " + digest) }
        return Self(kind: request.printer_sha256 != nil ? .proof : (request.rgb_sha256 != nil ? .a2u : .ua1),
                    title: request.title ?? "", condition: request.condition ?? "", bleedMM: request.bleed_mm ?? 0,
                    approved: String(decoding: data, as: UTF8.self), summary: lines.joined(separator: "\n\n"))
    }

    func withPointers(_ body: (UnsafePointer<NotumPrintSettings>) -> Void) {
        title.withCString { titlePointer in
            condition.withCString { conditionPointer in
                rgb.withUnsafeBytes { color in
                    cmyk.withUnsafeBytes { printer in
                        (approved ?? "").withCString { request in
                            var settings = NotumPrintSettings(
                                title: titlePointer, condition: conditionPointer,
                                rgb: color.bindMemory(to: UInt8.self).baseAddress, rgb_length: color.count,
                                cmyk: printer.bindMemory(to: UInt8.self).baseAddress, cmyk_length: printer.count,
                                bleed_mm: bleedMM, approved: request)
                            body(&settings)
                        }
                    }
                }
            }
        }
    }
}

enum Publication: Equatable {
    case pdf, html, review, project, svg(Int), png(Int), allSVG, allPNG, latex(String), specialized(PrintSettings)

    static let templates = ["article", "report", "book", "thesis", "ieee", "acm", "springer", "elsevier", "lncs", "revtex"]

    var target: String {
        switch self {
        case .pdf: "pdf"
        case .html: "html"
        case .project: "project"
        case .review: "review"
        case .svg: "svg"
        case .png: "png"
        case .allSVG: "svg.zip"
        case .allPNG: "png.zip"
        case .latex(let template): "latex:" + template
        case .specialized(let settings): settings.approved == nil ? settings.kind.rawValue : "requested"
        }
    }

    var page: Int {
        switch self {
        case .svg(let index), .png(let index): index
        default: 1
        }
    }
}

// Copy borrowed bytes synchronously. Swift never frees Rust allocations.
private func receive(_ run: (UnsafeMutableRawPointer, NotumReceiver) -> Void) throws -> Data {
    var result: Result<Data, Error> = .failure(ProjectError.diagnostic("No result returned."))
    withUnsafeMutablePointer(to: &result) { pointer in
        run(pointer) { context, success, bytes, count in
            let output = context.assumingMemoryBound(to: Result<Data, Error>.self)
            if success {
                output.pointee = .success(Data(bytes: bytes, count: count))
            } else {
                let message = String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
                output.pointee = .failure(ProjectError.diagnostic(message))
            }
        }
    }
    return try result.get()
}

private func coordinatedRead<T>(at url: URL, read: (URL) throws -> T) throws -> T {
    var coordinationError: NSError?
    var output: Result<T, Error> = .failure(ProjectError.invalidFolder)
    NSFileCoordinator().coordinate(readingItemAt: url, options: .withoutChanges, error: &coordinationError) { location in
        output = Result { try read(location) }
    }
    if let coordinationError { throw coordinationError }
    return try output.get()
}

struct ProjectComparison: Sendable {
    enum Choice: UInt8 { case inspect, clean, local, incoming }
    let summary: String
    let hasConflicts: Bool
    fileprivate let archives: [Data]

    fileprivate static func run(_ archives: [Data], _ choice: Choice) throws -> Data {
        guard archives.count == 3 else { throw ProjectError.invalidSource }
        func view(_ buffer: UnsafeRawBufferPointer) -> NotumArchive {
            NotumArchive(data: buffer.bindMemory(to: UInt8.self).baseAddress, length: buffer.count)
        }
        return try archives[0].withUnsafeBytes { base in
            try archives[1].withUnsafeBytes { local in
                try archives[2].withUnsafeBytes { incoming in
                    try receive { context, callback in
                        notum_compare(view(base), view(local), view(incoming), choice.rawValue, context, callback)
                    }
                }
            }
        }
    }
}

actor Compiler {
    func compare(_ files: [URL]) throws -> ProjectComparison {
        guard files.count == 3 else { throw ProjectError.invalidSource }
        let archives = try files.map { url in
            try Task.checkCancellation()
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            return try coordinatedRead(at: url) { file -> Data in
                let attrs = try FileManager.default.attributesOfItem(atPath: file.path)
                let limit = (32 << 20) + (256 << 10) + 4
                guard attrs[.type] as? FileAttributeType == .typeRegular,
                      let size = attrs[.size] as? Int, (4...limit).contains(size) else {
                    throw ProjectError.diagnostic("Choose a project transfer up to 32 MiB plus its manifest.")
                }
                let handle = try FileHandle(forReadingFrom: file)
                defer { try? handle.close() }
                guard let bytes = try handle.read(upToCount: size + 1), bytes.count == size else {
                    throw ProjectError.changed
                }
                return bytes
            }
        }
        let summary = try ProjectComparison.run(archives, .inspect)
        return ProjectComparison(summary: String(decoding: summary.dropFirst(), as: UTF8.self),
                                 hasConflicts: summary.first == 1, archives: archives)
    }

    func resolve(_ comparison: ProjectComparison, _ choice: ProjectComparison.Choice) throws -> Data {
        guard choice != .inspect else { throw ProjectError.invalidSource }
        try Task.checkCancellation()
        return try ProjectComparison.run(comparison.archives, choice)
    }

    func colorProfile(_ url: URL) throws -> Data {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        return try coordinatedRead(at: url) { file in
            let attrs = try FileManager.default.attributesOfItem(atPath: file.path)
            guard attrs[.type] as? FileAttributeType == .typeRegular,
                  let length = attrs[.size] as? Int, (132...16 << 20).contains(length) else {
                throw ProjectError.diagnostic("Select an ICC profile up to 16 MiB.")
            }
            let handle = try FileHandle(forReadingFrom: file)
            defer { try? handle.close() }
            guard let bytes = try handle.read(upToCount: length + 1), bytes.count == length else {
                throw ProjectError.diagnostic("The profile changed. Select it again.")
            }
            return bytes
        }
    }

    func render(_ source: String, file: URL? = nil, project: ProjectFolder? = nil,
                output: Publication = .pdf) throws -> Data {
        try Task.checkCancellation()
        let filename = file?.lastPathComponent ?? "main.notum"
        if case .specialized(let settings) = output,
           settings.title.utf8.contains(0) || settings.condition.utf8.contains(0) {
            throw ProjectError.diagnostic("Remove control characters from print settings.")
        }
        func compile(in folder: String?) throws -> Data {
            var input = source
            return try input.withUTF8 { buffer in
                try receive { context, callback in
                    func run(_ settings: UnsafePointer<NotumPrintSettings>?) {
                        notum_compile(buffer.baseAddress, buffer.count, folder, filename, output.target,
                                      output.page, settings, context, callback)
                    }
                    if case .specialized(let settings) = output { settings.withPointers { run($0) } }
                    else { run(nil) }
                }
            }
        }
        guard let project else { return try compile(in: nil) }
        guard let file else { throw ProjectError.invalidMember }
        try project.validate(file)
        return try coordinatedRead(at: file.deletingLastPathComponent()) { location in
            try project.validate(location, directory: true)
            return try compile(in: location.path)
        }
    }

    // Each transfer creates a new working folder. Reimport never merges or
    // overwrites another person's copy, even when the root names match.
    func importProject(_ url: URL, into documents: URL = .documentsDirectory,
                       temporary: URL = FileManager.default.temporaryDirectory) throws -> URL {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let manager = FileManager.default
        let identifier = UUID().uuidString
        let scratch = temporary.appending(component: identifier, directoryHint: .isDirectory)
        try manager.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? manager.removeItem(at: scratch) }
        let staging = scratch.appending(component: "project", directoryHint: .isDirectory)
        let root = try coordinatedRead(at: url) { location in
            try receive { context, callback in
                notum_import_project(location.path, staging.path, context, callback)
            }
        }
        let name = String(decoding: root, as: UTF8.self)
        let destination = documents.appending(component: "Project " + identifier.prefix(8), directoryHint: .isDirectory)
        try Task.checkCancellation()
        try manager.moveItem(at: staging, to: destination)
        return destination.appending(component: name)
    }
}

// Keep highlighting independent of the slower PDF worker.
actor Highlighter {
    func runs(_ source: String) throws -> [NotumHighlight] {
        try Task.checkCancellation()
        var result = [NotumHighlight]()
        var input = source
        withUnsafeMutablePointer(to: &result) { pointer in
            input.withUTF8 { buffer in
                notum_highlight(buffer.baseAddress, buffer.count, pointer) { context, spans, count in
                    context.assumingMemoryBound(to: [NotumHighlight].self).pointee =
                        Array(UnsafeBufferPointer(start: spans, count: count))
                }
            }
        }
        return result
    }
}
