import SwiftUI
import UniformTypeIdentifiers

struct LineIcon: View {
    let strokes: [[(CGFloat, CGFloat)]]
    init(_ strokes: [[(CGFloat, CGFloat)]]) { self.strokes = strokes }

    var body: some View {
        Path { path in
            for stroke in strokes {
                for (index, point) in stroke.enumerated() {
                    let p = CGPoint(x: point.0, y: point.1)
                    if index == 0 { path.move(to: p) } else { path.addLine(to: p) }
                }
            }
        }
        .stroke(style: StrokeStyle(lineWidth: 1.8, lineJoin: .round))
        .frame(width: 24, height: 24)
        .accessibilityHidden(true)
    }
}

extension Editor {
    var accent: Color { scheme == .dark ? Color(red: 0.77, green: 0.71, blue: 1) : Palette.accent }

    func icon(_ lines: [[(CGFloat, CGFloat)]], _ label: String, enabled: Bool = true,
              action: @escaping () -> Void) -> some View {
        Button(action: action) {
            LineIcon(lines).frame(width: TouchMetrics.target, height: TouchMetrics.target).contentShape(Rectangle())
        }
        .accessibilityLabel(label)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.4)
    }

    private func documents(_ plan: NotumLayout) {
        if plan.sidebar { workspace.documentsOpen.toggle() }
        else { panel = .documents }
    }

    func segmentWidth(_ mode: Mode) -> CGFloat {
        let font = UIFont.systemFont(ofSize: min(labelSize, 26), weight: .medium)
        let label = (mode.label as NSString).size(withAttributes: [.font: font])
        return max(TouchMetrics.target, ceil(label.width) + 2 * TouchMetrics.segmentPadding)
    }

    private var switcher: some View {
        HStack(spacing: TouchMetrics.spacing) {
            ForEach(Mode.allCases, id: \.self) { mode in
                Button {
                    doc.mode = mode
                } label: {
                    Text(mode.label)
                        .font(.system(size: min(labelSize, 26), weight: .medium))
                        .frame(width: segmentWidth(mode), height: TouchMetrics.target)
                        .background(mode == doc.mode ? Color(uiColor: .systemBackground) : .clear,
                                    in: RoundedRectangle(cornerRadius: 6))
                        .contentShape(Rectangle())
                }
                .accessibilityAddTraits(mode == doc.mode ? .isSelected : [])
            }
        }
        .padding(TouchMetrics.spacing)
        .background(scheme == .dark ? Color(uiColor: .tertiarySystemBackground) : Palette.track,
                    in: RoundedRectangle(cornerRadius: 9))
    }

    // Shortcut registration must survive moving a button to Actions.
    private var shortcuts: some View {
        ZStack {
            ForEach(Mode.allCases, id: \.self) { mode in
                Button(mode.label) { doc.mode = mode }.keyboardShortcut(mode.shortcut)
            }
            Button("Open") { workspace.pickFile() }.keyboardShortcut("o")
            Button("Save") { workspace.save(doc) }.keyboardShortcut("s")
        }
        .frame(width: 0, height: 0)
        .opacity(0)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    func header(_ plan: NotumLayout) -> some View {
        HStack(spacing: 0) {
            if plan.open { icon(Glyph.open, "Open") { workspace.pickFile() } }
            if plan.new_document { icon(Glyph.add, "New") { panel = .new } }
            if plan.documents { icon(Glyph.documents, "Documents") { documents(plan) } }
            Spacer(minLength: 0)
            if plan.modes { switcher }
            Spacer(minLength: 0)
            if plan.export_pdf { icon(Glyph.export, "Export PDF", enabled: canExport, action: exportPDF) }
            if plan.save {
                icon(Glyph.save, "Save") { workspace.save(doc) }
                    .foregroundStyle(doc.dirty ? Color.white : Color.primary)
                    .background(doc.dirty ? Palette.accent : .clear, in: RoundedRectangle(cornerRadius: 10))
            }
            icon(Glyph.more, "Actions") { panel = .actions }.keyboardShortcut("k")
        }
        .background { shortcuts }
        .padding(.horizontal, CGFloat(plan.header_padding))
        .frame(height: CGFloat(plan.bar_height))
        .background((scheme == .dark ? Color(uiColor: .secondarySystemBackground) : Palette.chrome).ignoresSafeArea(edges: .top))
    }

    func status(_ plan: NotumLayout) -> some View {
        HStack {
            Button { documents(plan) } label: {
                Text(statusTitle)
                    .fontWeight(.medium).lineLimit(1).truncationMode(.middle)
                    .foregroundStyle(doc.dirty ? accent : Color.primary)
                    .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
                    .contentShape(Rectangle())
            }
            Button { workspace.showDocumentation() } label: {
                LineIcon(Glyph.help)
                    .frame(width: 44, height: CGFloat(plan.status_height))
                    .contentShape(Rectangle())
            }
            .accessibilityLabel("Notum documentation")
            if rendering || preparingExport { ProgressView().controlSize(.mini) }
            Button { panel = hasIssue ? .problems : .outline } label: {
                Text(statusDetail).foregroundStyle(hasIssue ? Color.red : .secondary)
            }
        }
        .font(.system(size: 13))
        .padding(.horizontal, 14)
        .frame(height: CGFloat(plan.status_height))
        .overlay(alignment: .bottom) { Divider() }
    }

    private var hasIssue: Bool { diagnostic != nil || doc.draftIssue != nil || doc.conflict }

    private var statusTitle: String {
        if doc.conflict { return "Conflict • Save as…" }
        if !workspace.drafts.isEmpty { return "Recover drafts • Documents" }
        return workspace.notice ?? ((doc.dirty ? "● " : "") + doc.title)
    }

    private var statusDetail: String {
        if diagnostic != nil { return reader.bytes == nil ? "Preview error" : "Previous preview • Error" }
        if hasIssue { return "Save issue" }
        if doc.mode == .write && wordCount { return "\(words) words" }
        return reader.count == 1 ? "1 page" : "\(reader.count) pages"
    }

    func footer(_ plan: NotumLayout) -> some View {
        ViewThatFits(in: .horizontal) {
            footerRow(plan)
            ScrollView(.horizontal, showsIndicators: false) { footerRow(plan) }
        }
        .frame(height: CGFloat(plan.bar_height))
        .overlay(alignment: .top) { Divider() }
    }

    private func footerRow(_ plan: NotumLayout) -> some View {
        HStack(spacing: 0) {
            icon(Glyph.undo, "Undo") { editor.view?.undoManager?.undo() }
            icon(Glyph.redo, "Redo") { editor.view?.undoManager?.redo() }
            Spacer(minLength: 0)
            if plan.formatting {
                Button("Bold") { editor.wrap("**") }.frame(minWidth: TouchMetrics.target, minHeight: TouchMetrics.target)
                Spacer(minLength: 0)
                Button("Italic") { editor.wrap("*") }.frame(minWidth: TouchMetrics.target, minHeight: TouchMetrics.target)
                Spacer(minLength: 0)
            }
            Button("Insert") { panel = .insert }.frame(minWidth: 54, minHeight: TouchMetrics.target)
            Spacer(minLength: 0)
            icon(Glyph.find, "Find") { editor.find() }
            if plan.tools { icon(Glyph.tools, "Editing tools") { panel = .edit } }
        }
        .font(.system(size: min(labelSize, 26)))
        .lineLimit(1)
        .padding(.horizontal, CGFloat(plan.footer_padding))
    }

    func readingDock(width: CGFloat) -> some View {
        let wide = width >= 422
        let available = max(0, width - 2 * TouchMetrics.dockInset)
        let controls = HStack(spacing: 0) {
            icon(Glyph.previous, "Previous page", enabled: reader.page > 1) { reader.go(reader.page - 1) }
            Button { panel = .outline } label: {
                Text(width >= 345 ? "\(reader.page) / \(reader.count)" : "\(reader.page)")
                    .monospacedDigit().fontWeight(.semibold)
                    .frame(minWidth: TouchMetrics.target, minHeight: TouchMetrics.target)
            }.accessibilityLabel("Outline, page \(reader.page) of \(reader.count)")
            icon(Glyph.next, "Next page", enabled: reader.page < reader.count) { reader.go(reader.page + 1) }
            Spacer(minLength: 0)
            Divider().frame(height: 24)
            icon(Glyph.smaller, "Zoom out", enabled: reader.zoom > 1) { reader.setZoom(reader.zoom * 0.8) }
            Button { reader.setZoom(1) } label: {
                Text("\(Int((reader.zoom * 100).rounded()))%")
                    .monospacedDigit().foregroundStyle(.secondary)
                    .frame(minWidth: TouchMetrics.target, minHeight: TouchMetrics.target)
            }.accessibilityLabel("Fit width, \(Int((reader.zoom * 100).rounded())) percent")
            icon(Glyph.larger, "Zoom in", enabled: reader.zoom < 5) { reader.setZoom(reader.zoom * 1.25) }
            if wide { icon(Glyph.fit, "Fit width") { reader.setZoom(1) } }
        }
        .font(.system(size: min(labelSize, 26)))
        .lineLimit(1)
        return ViewThatFits(in: .horizontal) {
            controls
            ScrollView(.horizontal, showsIndicators: false) { controls }
        }
        .frame(width: min(available, wide ? 394 : 346), height: TouchMetrics.target)
        .background(Color(uiColor: .systemBackground), in: Capsule())
        .clipShape(Capsule())
        .overlay { Capsule().stroke(Color.primary.opacity(0.10)) }
        .shadow(color: .black.opacity(0.16), radius: 6, y: 3)
        .padding(.bottom, TouchMetrics.dockInset)
    }

    var canExport: Bool {
        !rendering && !preparingExport && diagnostic == nil && reader.bytes != nil
            && previewRevision == doc.revision && !doc.conflict && !doc.documentState.contains(.inConflict)
    }

    func exportPDF() {
        prepareExport(.pdf)
    }

    func prepareExport(_ output: Publication) {
        guard canExport, workspace.canPublish(doc), let preview = reader.bytes else { return }
        let file = doc.fileURL
        let name = file.deletingPathExtension().lastPathComponent
        let revision = doc.revision
        let source = doc.source
        let project = doc.project
        preparingExport = true
        Task { @MainActor in
            defer { preparingExport = false }
            do {
                // A companion may have changed in Files without any source edit.
                if let project {
                    let current = try await compiler.render(source, file: file, project: project)
                    guard current == preview else {
                        doc.refresh()
                        workspace.error = "The project changed. Check the updated preview and export again."
                        return
                    }
                }
                let data = output == .pdf ? preview
                    : try await compiler.render(source, file: file, project: project, output: output)
                guard workspace.current === doc, doc.revision == revision, doc.fileURL == file,
                      !doc.conflict, !doc.documentState.contains(.inConflict), workspace.canPublish(doc) else { return }
                switch output {
                case .review: return
                case .project:
                    review = try TransferReview(data: data, filename: name, revision: revision)
                case .pdf:
                    workspace.export(ExportFile(data: data, type: .pdf, name: name))
                case .specialized(let settings):
                    if settings.approved != nil {
                        workspace.export(ExportFile(data: data, type: .zip, name: name + "-requested"))
                    } else {
                        workspace.export(ExportFile(data: data, type: .pdf, name: "\(name).\(settings.kind.rawValue)"))
                    }
                case .html:
                    workspace.export(ExportFile(data: data, type: .html, name: name))
                case .svg(let page):
                    workspace.export(ExportFile(data: data, type: .svg, name: "\(name)-\(page)"))
                case .png(let page):
                    workspace.export(ExportFile(data: data, type: .png, name: "\(name)-\(page)"))
                case .allSVG, .allPNG:
                    let suffix = output == .allSVG ? ".svg" : ".png"
                    workspace.export(ExportFile(data: data, type: .zip, name: name + suffix))
                case .latex(let template):
                    workspace.export(ExportFile(data: data, type: .zip, name: "\(name).\(template)"))
                }
            } catch {
                if workspace.current === doc && doc.revision == revision {
                    doc.refresh()
                    workspace.error = error.localizedDescription
                }
            }
        }
    }
}
