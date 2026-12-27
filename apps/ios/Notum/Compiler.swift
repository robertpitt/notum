import Foundation

enum Preview {
    case pdf(Data)
    case error(String)
}

actor Compiler {
    func render(_ source: String) throws -> Preview {
        try Task.checkCancellation()
        var result = Preview.error("No preview returned.")
        var input = source
        withUnsafeMutablePointer(to: &result) { pointer in
            input.withUTF8 { buffer in
                notum_preview(buffer.baseAddress, buffer.count, UnsafeMutableRawPointer(pointer)) { context, success, bytes, count in
                    let output = context.assumingMemoryBound(to: Preview.self)
                    output.pointee = success
                        ? .pdf(Data(bytes: bytes, count: count))
                        : .error(String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self))
                }
            }
        }
        return result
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
