import Foundation
import PDFKit

@main
struct Smoke {
    static func main() async throws {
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
        guard case .pdf(let bytes) = try await compiler.render(source),
              let document = PDFDocument(data: bytes), document.pageCount > 1,
              document.string?.contains("Kitchen") == true,
              case .error(let message) = try await compiler.render("@include(\"missing.notum\")"),
              !message.isEmpty,
              case .pdf = try await compiler.render("Café") else {
            fatalError("Preview, diagnostics or recovery failed")
        }
        print("Kitchen Sync passed with \(document.pageCount) pages")
    }
}
