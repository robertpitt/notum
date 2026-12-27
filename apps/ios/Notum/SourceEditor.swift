import SwiftUI
import UIKit

struct SourceEditor: UIViewRepresentable {
    @Binding var source: String
    let tools: EditingTools
    let textSize: Int
    let linked: Bool
    let reader: Reader
    @Environment(\.dynamicTypeSize) private var size

    func makeCoordinator() -> Coordinator { Coordinator(source: $source) }

    func makeUIView(context: Context) -> UITextView {
        let view = tools.view ?? UITextView()
        view.delegate = context.coordinator
        view.isFindInteractionEnabled = true
        tools.view = view
        view.autocorrectionType = .no
        view.autocapitalizationType = .none
        view.spellCheckingType = .no
        view.smartQuotesType = .no
        view.smartDashesType = .no
        view.backgroundColor = .clear
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {
        let editor = context.coordinator
        editor.source = $source
        editor.linkedReader = linked ? reader : nil
        guard view.markedTextRange == nil else { return }
        let changed = !view.text.utf8.elementsEqual(source.utf8)
        guard changed || editor.size != size || editor.points != textSize else { return }
        editor.size = size
        editor.points = textSize
        if changed { view.text = source }
        editor.highlight(view, delay: false)
    }

    @MainActor
    final class Coordinator: NSObject, UITextViewDelegate {
        var source: Binding<String>
        var size: DynamicTypeSize?
        var points = 14
        weak var linkedReader: Reader?

        func scrollViewDidScroll(_ scrollView: UIScrollView) {
            guard let reader = linkedReader, reader.count > 1,
                  scrollView.isDragging || scrollView.isDecelerating else { return }
            let extent = scrollView.contentSize.height - scrollView.bounds.height
            guard extent > 0 else { return }
            let fraction = min(1, max(0, scrollView.contentOffset.y / extent))
            let page = min(reader.count, 1 + Int(fraction * CGFloat(reader.count)))
            if page != reader.page { reader.go(page) }
        }
        private let highlighter = Highlighter()
        private var pending: Task<Void, Never>?

        init(source: Binding<String>) { self.source = source }

        func textViewDidChange(_ view: UITextView) {
            source.wrappedValue = view.text
            highlight(view, delay: true)
        }

        func highlight(_ view: UITextView, delay: Bool) {
            pending?.cancel()
            guard view.markedTextRange == nil else { return }
            let snapshot = view.text ?? ""
            pending = Task { [weak view, highlighter, points] in
                if delay { try? await Task.sleep(for: .milliseconds(100)) }
                guard let runs = try? await highlighter.runs(snapshot),
                      !Task.isCancelled, let view, view.markedTextRange == nil,
                      view.text.utf8.elementsEqual(snapshot.utf8) else { return }
                Self.apply(runs, to: view, size: points)
            }
        }

        private static func apply(_ runs: [NotumHighlight], to view: UITextView, size: Int) {
            let points = UIFontMetrics.default.scaledValue(for: CGFloat(size), compatibleWith: view.traitCollection)
            let regular = UIFont.monospacedSystemFont(ofSize: points, weight: .regular)
            let bold = UIFont.monospacedSystemFont(ofSize: points, weight: .semibold)
            let italic = regular.fontDescriptor.withSymbolicTraits(.traitItalic)
                .map { UIFont(descriptor: $0, size: points) } ?? regular
            typealias Attributes = [NSAttributedString.Key: Any]
            let base: Attributes = [.font: regular, .foregroundColor: UIColor.label]
            var styles: [UInt32: Attributes] = [:]
            // Only mutate attributes. Replacing attributedText would reset selection and undo.
            let storage = view.textStorage
            storage.beginEditing()
            storage.setAttributes(base, range: NSRange(location: 0, length: storage.length))
            for run in runs {
                let key = run.rgb | (run.bold ? 1 << 24 : 0) | (run.italic ? 1 << 25 : 0)
                if styles[key] == nil {
                    let rgb = run.rgb
                    let color = UIColor { traits in
                        // The shared palette targets white paper. Lift it on dark backgrounds.
                        func channel(_ shift: Int) -> CGFloat {
                            let value = CGFloat((rgb >> shift) & 255) / 255
                            return traits.userInterfaceStyle == .dark ? 0.5 + value * 0.5 : value
                        }
                        return UIColor(red: channel(16), green: channel(8), blue: channel(0), alpha: 1)
                    }
                    styles[key] = [.foregroundColor: color, .font: run.bold ? bold : run.italic ? italic : regular]
                }
                let range = NSRange(location: Int(run.location), length: Int(run.length))
                storage.addAttributes(styles[key]!, range: range)
            }
            storage.endEditing()
            view.typingAttributes = base
        }
    }
}

@MainActor
final class EditingTools {
    var view: UITextView?

    func wrap(_ marker: String) {
        guard let view, let range = view.selectedTextRange else { return }
        let selection = view.selectedRange
        let text = view.text(in: range) ?? ""
        view.replace(range, withText: marker + text + marker)
        view.selectedRange = NSRange(location: selection.location + marker.utf16.count, length: selection.length)
    }

    func find() {
        view?.findInteraction?.presentFindNavigator(showingReplace: true)
    }
}
