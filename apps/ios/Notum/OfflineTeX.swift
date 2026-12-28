// An explicitly started, local proof of the editable ZIP. Only the reviewed
// worker is bundled. Both input files, including the engine kit, stay private.
import Foundation
import WebKit

@MainActor
final class OfflineTeX {
    struct Failure: LocalizedError {
        var errorDescription: String?
        init(_ message: String) { errorDescription = message }
    }

    private let view: WKWebView
    private(set) var report = ""

    init() throws {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        view = WKWebView(frame: .zero, configuration: configuration)
        func script(_ name: String) throws -> String {
            guard let url = Bundle.main.url(forResource: name, withExtension: "js") else {
                throw Failure("The local TeX worker is missing.")
            }
            return try String(contentsOf: url, encoding: .utf8)
        }
        let html = """
        <!doctype html><meta charset="utf-8">
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval' blob:; worker-src blob:">
        <script id="engine" type="text/plain">\(try script("tex-worker"))</script>
        <script>\(try script("TeXBridge"))</script>
        """
        // Synthetic secure origin for WebCrypto. The policy forbids requests,
        // subframes and external scripts, including within the blob worker.
        view.loadHTMLString(html, baseURL: URL(string: "https://notum.invalid/"))
    }

    private func status() async throws -> Int {
        let text = try await view.evaluateJavaScript("mobileTeX.status()") as? String ?? ""
        if text.first == "!" { throw Failure(String(text.dropFirst())) }
        guard let count = Int(text), (0...32 << 20).contains(count) else {
            throw Failure("Invalid TeX worker response.")
        }
        return count
    }

    private func send(_ url: URL, limit: Int) async throws {
        let access = url.startAccessingSecurityScopedResource()
        defer { if access { url.stopAccessingSecurityScopedResource() } }
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        let size = try handle.seekToEnd()
        guard size > 0 && size <= limit else {
            throw Failure("Select a nonempty file up to \(limit >> 20) MiB.")
        }
        try handle.seek(toOffset: 0)
        var count = 0
        while let data = try await Task.detached(operation: { try handle.read(upToCount: 384 << 10) }).value,
              !data.isEmpty {
            try Task.checkCancellation()
            count += data.count
            guard count <= limit else { throw Failure("Input size changed.") }
            // Base64 contains no quotes, backslashes or script delimiters.
            let script = "mobileTeX.push('\(data.base64EncodedString())') ? 'ok' : 'rejected'"
            let accepted = try await view.evaluateJavaScript(script)
            guard accepted as? String == "ok" else { throw Failure("Could not load the TeX inputs.") }
        }
        guard count == size else { throw Failure("Input size changed.") }
        if try await view.evaluateJavaScript("mobileTeX.finish() ? 'ok' : 'rejected'") as? String != "ok" {
            _ = try await status()
            throw Failure("Could not parse the selected file.")
        }
    }

    func proof(zip: URL, kit: URL) async throws -> Data {
        defer {
            view.evaluateJavaScript("mobileTeX.stop()", completionHandler: nil)
            view.stopLoading()
        }
        let start = ContinuousClock.now
        while view.isLoading {
            if ContinuousClock.now - start > .seconds(15) { throw Failure("Cannot start the TeX worker.") }
            try await Task.sleep(for: .milliseconds(30))
        }
        try await send(zip, limit: 32 << 20)
        try await send(kit, limit: 96 << 20)
        let deadline = ContinuousClock.now + .seconds(65)
        var length = try await status()
        while length == 0 {
            if ContinuousClock.now > deadline { throw Failure("Local TeX timed out.") }
            try await Task.sleep(for: .milliseconds(150))
            length = try await status()
        }
        report = try await view.evaluateJavaScript("mobileTeX.report()") as? String ?? ""
        var pdf = Data()
        while pdf.count < length {
            try Task.checkCancellation()
            guard let chunk = try await view.evaluateJavaScript("mobileTeX.part(\(pdf.count))") as? String,
                  let bytes = Data(base64Encoded: chunk), !bytes.isEmpty, pdf.count + bytes.count <= length else {
                throw Failure("Incomplete TeX proof.")
            }
            pdf.append(bytes)
        }
        guard pdf.starts(with: "%PDF-".utf8) else { throw Failure("No TeX proof generated.") }
        return pdf
    }
}
