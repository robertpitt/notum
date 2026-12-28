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
            LineIcon(lines).frame(width: 46, height: 48).contentShape(Rectangle())
        }
        .accessibilityLabel(label)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.4)
    }

    func header(width: CGFloat) -> some View {
        HStack(spacing: 0) {
            if width >= 317 {
                icon(Glyph.open, "Open") { workspace.pickFile() }.keyboardShortcut("o")
            }
            if width >= 370 { icon(Glyph.add, "New") { panel = .new } }
            if width > 610 { icon(Glyph.documents, "Documents") { panel = .documents } }
            Spacer(minLength: 0)
            HStack(spacing: 3) {
                ForEach(Mode.allCases, id: \.self) { mode in
                    Button {
                        doc.mode = mode
                    } label: {
                        Text(mode.rawValue)
                            .font(.system(size: 14, weight: mode == doc.mode ? .medium : .regular))
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .background(mode == doc.mode ? Color(uiColor: .systemBackground) : .clear,
                                        in: RoundedRectangle(cornerRadius: 6))
                            .contentShape(Rectangle())
                    }
                    .keyboardShortcut(mode.shortcut)
                    .accessibilityAddTraits(mode == doc.mode ? .isSelected : [])
                }
            }
            .padding(3)
            .frame(maxWidth: 182)
            .background(scheme == .dark ? Color(uiColor: .tertiarySystemBackground) : Palette.track,
                        in: RoundedRectangle(cornerRadius: 9))
            Spacer(minLength: 0)
            if width > 610 { icon(Glyph.export, "Export PDF", enabled: canExport, action: exportPDF) }
            icon(Glyph.save, "Save") { workspace.save(doc) }
                .keyboardShortcut("s")
                .foregroundStyle(doc.dirty ? Color.white : Color.primary)
                .background(doc.dirty ? Palette.accent : .clear, in: RoundedRectangle(cornerRadius: 10))
            icon(Glyph.more, "Actions") { panel = .actions }.keyboardShortcut("k")
        }
        .padding(.horizontal, width >= 340 ? 6 : 0)
        .frame(height: 54)
        .background((scheme == .dark ? Color(uiColor: .secondarySystemBackground) : Palette.chrome).ignoresSafeArea(edges: .top))
    }

    var status: some View {
        HStack {
            Button { panel = .documents } label: {
                Text(statusTitle)
                    .fontWeight(.medium).lineLimit(1).truncationMode(.middle)
                    .foregroundStyle(doc.dirty ? accent : Color.primary)
                    .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
                    .contentShape(Rectangle())
            }
            if rendering || preparingExport { ProgressView().controlSize(.mini) }
            Button { panel = hasIssue ? .problems : .outline } label: {
                Text(statusDetail).foregroundStyle(hasIssue ? Color.red : .secondary)
            }
        }
        .font(.system(size: 13))
        .padding(.horizontal, 14)
        .frame(height: 32)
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

    func footer(width: CGFloat) -> some View {
        HStack(spacing: 0) {
            if doc.mode == .write || (doc.mode == .split && width >= 770) {
                icon(Glyph.undo, "Undo") { editor.view?.undoManager?.undo() }
                icon(Glyph.redo, "Redo") { editor.view?.undoManager?.redo() }
                Spacer(minLength: 0)
                if width >= 345 {
                    Button("Bold") { editor.wrap("**") }.frame(minWidth: 48, minHeight: 44)
                    Spacer(minLength: 0)
                    Button("Italic") { editor.wrap("*") }.frame(minWidth: 48, minHeight: 44)
                    Spacer(minLength: 0)
                }
                Button("Insert") { panel = .insert }.frame(minWidth: 54, minHeight: 44)
                Spacer(minLength: 0)
                icon(Glyph.find, "Find") { editor.find() }
                if width >= 560 { icon(Glyph.tools, "Editing tools") { panel = .edit } }
            }
            if doc.mode != .write {
                if width >= 770 { Spacer() }
                icon(Glyph.previous, "Previous page", enabled: reader.page > 1) { reader.go(reader.page - 1) }
                Button {
                    panel = .outline
                } label: {
                    Text(reader.count == 0 ? "—" : width < 345 ? "\(reader.page)" : "\(reader.page) / \(reader.count)")
                        .monospacedDigit().frame(minWidth: 44, minHeight: 44)
                }.accessibilityLabel("Outline, page \(reader.page) of \(reader.count)")
                icon(Glyph.next, "Next page", enabled: reader.page < reader.count) { reader.go(reader.page + 1) }
                Spacer(minLength: 0)
                HStack(spacing: 0) {
                    icon(Glyph.smaller, "Zoom out", enabled: reader.zoom > 1) { reader.setZoom(reader.zoom * 0.8) }
                    Button { reader.setZoom(1) } label: {
                        Text("\(Int((reader.zoom * 100).rounded()))%")
                            .monospacedDigit().fontWeight(.medium)
                            .foregroundStyle(accent)
                            .frame(width: 62, height: 44)
                            .background(scheme == .dark ? Palette.accent.opacity(0.35) : Palette.selected,
                                        in: RoundedRectangle(cornerRadius: 8))
                    }.accessibilityLabel("Fit width, \(Int((reader.zoom * 100).rounded())) percent")
                    icon(Glyph.larger, "Zoom in", enabled: reader.zoom < 5) { reader.setZoom(reader.zoom * 1.25) }
                    if width >= 422 { icon(Glyph.fit, "Fit width") { reader.setZoom(1) } }
                }
                .background(scheme == .dark ? Color(uiColor: .secondarySystemBackground) : Palette.panel,
                            in: RoundedRectangle(cornerRadius: 12))
                .disabled(reader.count == 0)
            }
        }
        .font(.system(size: 14))
        .padding(.horizontal, width >= 360 ? 10 : 2)
        .frame(height: 54)
        .overlay(alignment: .top) { Divider() }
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
