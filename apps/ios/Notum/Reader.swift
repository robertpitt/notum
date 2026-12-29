import PDFKit
import SwiftUI

@MainActor
final class Reader: NSObject, ObservableObject {
    @Published private(set) var page = 1
    @Published private(set) var count = 0
    @Published private(set) var zoom: CGFloat = 1
    let view = PageView()
    private(set) var bytes: Data?
    private var fit: CGFloat = 0
    private var widest: CGFloat = 0

    override init() {
        super.init()
        view.displayMode = .singlePageContinuous
        view.displayDirection = .vertical
        view.autoScales = false
        view.pageBreakMargins = UIEdgeInsets(top: 7, left: 8, bottom: 7, right: 8)
        view.backgroundColor = UIColor(Palette.canvas)
        view.resized = { [weak self] in self?.resize() }
        for name in [Notification.Name.PDFViewPageChanged, .PDFViewScaleChanged] {
            NotificationCenter.default.addObserver(self, selector: #selector(changed), name: name, object: view)
        }
    }

    func load(_ data: Data) -> Bool {
        guard let pdf = PDFDocument(data: data), pdf.pageCount > 0 else { return false }
        bytes = data
        let target = min(page, pdf.pageCount)
        count = pdf.pageCount
        widest = (0..<count).compactMap { pdf.page(at: $0)?.bounds(for: .cropBox).width }.max() ?? 0
        fit = 0
        view.document = pdf
        resize()
        go(target)
        return true
    }

    private func resize() {
        guard view.bounds.width > 16, widest > 0 else { return }
        let widthScale = (view.bounds.width - 16) / widest
        guard widthScale != fit else { return }
        fit = widthScale
        view.maxScaleFactor = fit * 5
        view.minScaleFactor = fit
        view.scaleFactor = fit * zoom
    }

    @objc private func changed() {
        // Notifications can arrive during layout or while replacing the PDF.
        DispatchQueue.main.async { [weak self] in
            guard let self, let pdf = view.document, let current = view.currentPage else { return }
            let index = pdf.index(for: current)
            if index < count && page != index + 1 { page = index + 1 }
            if fit > 0 {
                let value = min(5, max(1, view.scaleFactor / fit))
                if abs(zoom - value) > 0.001 { zoom = value }
            }
        }
    }

    func go(_ number: Int) {
        guard (1...max(1, count)).contains(number),
              let target = view.document?.page(at: number - 1) else { return }
        page = number
        let bounds = target.bounds(for: .cropBox)
        view.go(to: PDFDestination(page: target, at: CGPoint(x: bounds.minX, y: bounds.maxY)))
    }

    func setZoom(_ value: CGFloat) {
        zoom = min(5, max(1, value))
        if fit > 0 { view.scaleFactor = fit * zoom }
    }
}

final class PageView: PDFView {
    var resized: (() -> Void)?
    var dockClearance: CGFloat = 0 {
        didSet { if oldValue != dockClearance { setNeedsLayout() } }
    }
    override func layoutSubviews() {
        super.layoutSubviews()
        resized?()
        // Reserve space only at the end of the scrollable document.
        var ancestor = documentView?.superview
        while let view = ancestor, view !== self {
            if let scroll = view as? UIScrollView {
                if scroll.contentInset.bottom != dockClearance {
                    scroll.contentInset.bottom = dockClearance
                }
                break
            }
            ancestor = view.superview
        }
    }
}

struct Pages: UIViewRepresentable {
    let reader: Reader
    let dock: Bool
    func makeUIView(context: Context) -> PageView { reader.view }
    func updateUIView(_ view: PageView, context: Context) {
        view.dockClearance = dock ? TouchMetrics.dockClearance : 0
    }
}
