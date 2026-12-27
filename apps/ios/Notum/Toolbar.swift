import SwiftUI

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
                icon(Glyph.open, "Open") { workspace.importing = true }.keyboardShortcut("o")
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
                Text(workspace.notice ?? ((doc.dirty ? "● " : "") + doc.name))
                    .fontWeight(.medium).lineLimit(1).truncationMode(.middle)
                    .foregroundStyle(doc.dirty ? accent : Color.primary)
                    .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
                    .contentShape(Rectangle())
            }
            if rendering { ProgressView().controlSize(.mini) }
            Button { panel = diagnostic == nil ? .outline : .problems } label: {
                Text(diagnostic != nil ? "Preview error" :
                        doc.mode == .write && wordCount ? "\(words) words" :
                        reader.count == 1 ? "1 page" : "\(reader.count) pages")
                    .foregroundStyle(diagnostic != nil ? Color.red : .secondary)
            }
        }
        .font(.system(size: 13))
        .padding(.horizontal, 14)
        .frame(height: 32)
        .overlay(alignment: .bottom) { Divider() }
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

    var canExport: Bool { !rendering && diagnostic == nil && reader.bytes != nil }

    func exportPDF() {
        guard canExport, let data = reader.bytes else { return }
        workspace.export(ExportFile(data: data, type: .pdf, name: doc.fileURL.deletingPathExtension().lastPathComponent))
    }
}
