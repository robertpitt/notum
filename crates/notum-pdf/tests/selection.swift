// Apple PDFKit's public page selection and search APIs, without a window or clipboard.
import Foundation
import PDFKit

struct Readback: Encodable {
    let selection: String
    let wordHits: [String]
    let phraseHits: [String]
}

let arguments = CommandLine.arguments
guard arguments.count == 5,
      let document = PDFDocument(url: URL(fileURLWithPath: arguments[1])),
      let index = Int(arguments[2]),
      let page = document.page(at: index)
else {
    throw CocoaError(.fileReadCorruptFile)
}

func search(_ text: String) -> [String] {
    document.findString(text, withOptions: [])
        .filter { hit in hit.pages.contains(page) }
        .compactMap { hit in hit.string }
}

let readback = Readback(
    selection: page.selection(for: page.bounds(for: .mediaBox))?.string ?? "",
    wordHits: search(arguments[3]),
    phraseHits: search(arguments[4])
)
FileHandle.standardOutput.write(try JSONEncoder().encode(readback))
