//! The phone uses a searchable action list in place of desktop menus.
use super::{Command as C, Panel as P, Viewer, accessibility::Accessible, toolbar::BAR};
use gpui::{Context, FontWeight, Role, div, prelude::*, px, rgb};
use notem_ui::{Density::Touch, Icon, TEMPLATES, bar, color::*, row};
use notum_analysis::SymbolKind;
use notum_diagnostics::FileId;
use notum_ide::authoring::{BLOCKS, TEXT};

impl P {
    fn title(self) -> &'static str {
        match self {
            P::Main => "Actions",
            P::Help => "Command help",
            P::Documents => "Documents",
            P::New => "New document",
            P::Edit => "Editing tools",
            P::Insert => "Insert",
            P::Outline => "Outline",
            P::Suggestions => "Suggestions",
            P::Problems => "Problems and fixes",
            P::Export => "Export",
            P::Settings => "Settings",
            P::Discard => "Unsaved changes",
            P::Conflict => "File changed",
        }
    }
}

type Items = Vec<(String, C)>;

impl Viewer {
    pub(super) fn menu(&self, panel: P, cx: &mut Context<Self>) -> impl IntoElement {
        let mut items = self.items(panel);
        if !self.query.is_empty() {
            if panel == P::Main {
                for p in [
                    P::Documents,
                    P::New,
                    P::Edit,
                    P::Insert,
                    P::Export,
                    P::Settings,
                    P::Outline,
                ] {
                    items.extend(self.items(p));
                }
            }
            items.retain(|(name, _)| name.to_lowercase().contains(&self.query));
        }
        let title = if self.query.is_empty() {
            panel.title().to_owned()
        } else {
            format!("“{}”", self.query)
        };
        let header = bar(BAR)
            .bg(rgb(CHROME))
            .px_1()
            .when(!matches!(panel, P::Main | P::Discard | P::Conflict), |h| {
                h.child(self.icon(Icon::Back, "Back", C::Panel(P::Main), true, cx))
            })
            .child(
                div()
                    .flex_1()
                    .pl_3()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(18.))
                    .child(title),
            )
            .when(!matches!(panel, P::Discard | P::Help | P::Conflict), |h| {
                h.child(self.icon(Icon::Find, "Filter actions", C::Filter, true, cx))
            })
            .child(self.icon(Icon::Close, "Dismiss", C::Dismiss, true, cx));
        let empty = if !self.query.is_empty() {
            "No matches"
        } else if self.raster.analysis().is_none() {
            "Analysing…"
        } else {
            match panel {
                P::Problems => "No problems found",
                P::Outline => "No headings found",
                _ => "No suggestions at this position",
            }
        };
        let list = div()
            .id(("action-list", panel as usize))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.menu_scroll)
            .p_3()
            .bg(rgb(SURFACE))
            .when(panel == P::Conflict, |list| {
                let doc = self.docs.current();
                let reason = match doc.external {
                    Some(crate::workspace::External::Unavailable) => {
                        "is no longer available. Reopen it or save a copy."
                    }
                    _ if doc.dirty() => "changed outside Notum. Save a copy to keep both versions.",
                    _ => "changed outside Notum. Reload to read the updated file.",
                };
                list.child(div().p_3().child(format!("{} {reason}", doc.name)))
            })
            .when(panel == P::Discard, |list| {
                list.child(div().p_3().child(format!(
                    "Discard your changes to {}?",
                    self.docs.current().name
                )))
            })
            .when(panel == P::Help, |list| {
                if let Some(docs) = self.help() {
                    list.child(
                        div()
                            .p_3()
                            .text_color(rgb(ACCENT))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(docs.signature),
                    )
                    .child(div().p_3().child(docs.description))
                    .when_some(docs.body, |l, body| {
                        l.child(div().p_3().bg(rgb(PANEL)).child(body))
                    })
                } else {
                    list.child(
                        div()
                            .p_3()
                            .child("Place the cursor on a command name to see its documentation."),
                    )
                }
            })
            .when(items.is_empty() && panel != P::Help, |list| {
                list.child(div().p_3().text_color(rgb(SUBTLE)).child(empty))
            })
            .children(items.into_iter().enumerate().map(|(i, (name, cmd))| {
                let selected = matches!(cmd, C::Switch(n) if self.docs.active==n)
                    || matches!(cmd, C::Format(f) if self.preferences.format==f);
                let nested = matches!(cmd, C::Panel(_));
                let icon = match cmd {
                    C::Open => Some(Icon::Open),
                    C::Panel(P::New) => Some(Icon::Add),
                    C::Panel(P::Documents) => Some(Icon::Documents),
                    C::Panel(P::Edit) => Some(Icon::Menu),
                    C::Panel(P::Insert) => Some(Icon::Insert),
                    C::Panel(P::Settings) => Some(Icon::Tools),
                    C::Panel(P::Outline) => Some(Icon::Outline),
                    C::Panel(P::Problems) => Some(Icon::Find),
                    C::Panel(P::Export) => Some(Icon::Export),
                    C::Save(_) => Some(Icon::Save),
                    C::Close => Some(Icon::Close),
                    _ => None,
                };
                row(("action", i), selected, Touch)
                    .accessible(&self.access, &name, &cmd)
                    .role(Role::Button)
                    .aria_label(name.clone())
                    .min_h(px(Touch.height()))
                    .h_auto()
                    .py_2()
                    .text_size(px(15.))
                    .when(matches!(cmd, C::Discard), |b| b.text_color(rgb(ERROR)))
                    .when(panel == P::Main && self.query.is_empty(), |r| {
                        r.gap(px(14.))
                            .when_some(icon, |r, icon| r.child(icon.paint(ACCENT)))
                            .when(matches!(cmd, C::Panel(P::Documents) | C::Close), |r| {
                                r.border_t_1().border_color(rgb(RULE))
                            })
                    })
                    .child(div().min_w_0().flex_1().child(name))
                    .when(nested, |b| b.child(Icon::Chevron.paint(SUBTLE)))
                    .when(selected, |b| b.child(Icon::Check.paint(ACCENT)))
                    .on_click(cx.listener(move |v, _, _, cx| v.dispatch(cmd.clone(), cx)))
            }));
        let dialog = self.layout.panels == notem_ui::PanelPresentation::Dialog;
        let region = if dialog {
            self.layout.panel_region
        } else {
            self.layout.toolbar_region
        };
        let width = if dialog {
            region.width.min(570.)
        } else {
            region.width
        };
        div()
            .absolute()
            .left(px(region.x + (region.width - width) / 2.))
            .top(px(region.y))
            .w(px(width))
            .h(px(region.height))
            .bg(rgb(SURFACE))
            .when(dialog, |el| el.rounded_xl().shadow_lg().overflow_hidden())
            .flex()
            .flex_col()
            .child(header)
            .child(list)
    }

    fn items(&self, panel: P) -> Items {
        let mut items = Items::new();
        let mut push = |name: &str, cmd| items.push((name.to_owned(), cmd));
        match panel {
            P::Main => {
                if self
                    .layout
                    .toolbar
                    .overflows(notem_ui::ToolbarAction::Modes)
                {
                    for mode in notem_ui::Mode::ALL {
                        push(mode.label(), C::Mode(mode));
                    }
                }
                if self.can_focus() {
                    push("Focus reading", C::Focus);
                }
                push("New document", C::Panel(P::New));
                push("Open…", C::Open);
                push("Save", C::Save(false));
                push("Save as…", C::Save(true));
                for p in [
                    P::Documents,
                    P::Export,
                    P::Insert,
                    P::Edit,
                    P::Outline,
                    P::Problems,
                    P::Settings,
                ] {
                    push(p.title(), C::Panel(p));
                }
                push("Close document", C::Close);
                push("Open project folder…", C::Project);
                push("Edit included file in a copy…", C::Member);
                if self.mode() == notem_ui::Mode::Split && self.env.paginated {
                    push("Previous page", C::Previous);
                    push("Next page", C::Next);
                    push("Zoom out", C::Smaller);
                    push("Zoom in", C::Larger);
                    push("Fit width", C::Fit);
                }
            }
            P::New => {
                for (i, t) in TEMPLATES.iter().enumerate() {
                    push(t.label, C::New(i));
                }
            }
            P::Documents => {
                for (i, t) in self.docs.tabs.iter().enumerate() {
                    push(
                        &format!("{}{}", if t.dirty() { "•  " } else { "" }, t.name),
                        C::Switch(i),
                    );
                }
                push("New document", C::Panel(P::New));
                push("Open…", C::Open);
                push("Open project folder…", C::Project);
                push("Edit included file in a copy…", C::Member);
                push("Close current document", C::Close);
            }
            P::Conflict => {
                let doc = self.docs.current();
                if !doc.dirty()
                    && matches!(doc.external, Some(crate::workspace::External::Changed(_)))
                {
                    push("Reload from disk", C::Reload);
                }
                push("Save a copy…", C::Save(true));
                push("Keep local version", C::Dismiss);
            }
            P::Discard => {
                push("Keep editing", C::Dismiss);
                push("Save and close", C::Save(false));
                push("Discard changes and close", C::Discard);
            }
            P::Help => {}
            P::Edit => {
                push("Command help", C::Panel(P::Help));
                push("Toggle code folding", C::Edit("fold"));
                push("Unfold all", C::Edit("unfoldAll"));
                push("Next problem", C::Problem(false));
                push("Previous problem", C::Problem(true));
                push("Suggestions", C::Panel(P::Suggestions));
                push("Go to definition", C::Definition);
                for (name, key) in [
                    ("Find in source", "find"),
                    ("Find and replace", "replace"),
                    ("Next match", "nextMatch"),
                    ("Previous match", "prevMatch"),
                    ("Go to line…", "go"),
                    ("Undo", "undo"),
                    ("Redo", "redo"),
                    ("Cut", "cut"),
                    ("Copy", "copy"),
                    ("Paste", "paste"),
                    ("Select all", "selectAll"),
                    ("Toggle line comment", "toggleComment"),
                    ("Select line", "selectLine"),
                    ("Delete line", "deleteLine"),
                    ("Move lines up", "moveUp"),
                    ("Move lines down", "moveDown"),
                    ("Duplicate lines up", "duplicateUp"),
                    ("Duplicate lines down", "duplicate"),
                ] {
                    push(name, C::Edit(key));
                }
            }
            P::Insert => {
                push("Bold", C::Wrap("**"));
                push("Italic", C::Wrap("*"));
                push("Suggestions", C::Panel(P::Suggestions));
                push("Next snippet field", C::Edit("nextField"));
                for (i, (label, _, _)) in TEXT.iter().chain(BLOCKS).enumerate() {
                    push(label, C::Snippet(i));
                }
                if let Some(a) = self.raster.analysis() {
                    for s in &a.symbols {
                        let name = &s.name;
                        match s.kind {
                            SymbolKind::Citation => push(
                                &format!("Citation   {name}"),
                                C::Insert(format!("[@{name}]")),
                            ),
                            SymbolKind::Label => push(
                                &format!("Cross-reference   {name}"),
                                C::Insert(format!("@ref(\"{name}\")")),
                            ),
                            _ => {}
                        }
                    }
                }
            }
            P::Export => {
                for (name, ext) in [
                    ("PDF document", "pdf"),
                    ("HTML document", "html"),
                    ("Current page as SVG", "svg"),
                    ("Current page as PNG", "png"),
                    ("All SVG pages (.zip)", "svg.zip"),
                    ("All PNG pages (.zip)", "png.zip"),
                ] {
                    push(name, C::Export(ext));
                }
                push("Share PDF…", C::Share("pdf"));
                push("Share current page as PNG…", C::Share("png"));
                push("Share current page as SVG…", C::Share("svg"));
                push("Save project copy…", C::Export("notum-project"));
                push("Compare project copies…", C::Merge);
                push("Review project outputs…", C::Export("requested.zip"));
                push("Recompile a LaTeX ZIP…", C::ProofTeX);
                push("PDF/UA-1 for review…", C::Export("ua1.pdf"));
                push("PDF/A-2u with RGB profile…", C::Export("a2u.pdf"));
                push("Print proof with bleed…", C::Export("proof.pdf"));
                for template in notum_latex::Template::ALL {
                    let name = template.name();
                    push(&format!("Editable LaTeX · {name} (.zip)"), C::Export(name));
                }
            }
            P::Settings => {
                push("Increase text size", C::Font(1));
                push("Decrease text size", C::Font(-1));
                push("Reset text size", C::Font(0));
                push(
                    if self.preferences.linked_scroll {
                        "Unlink scrolling"
                    } else {
                        "Link scrolling"
                    },
                    C::Link,
                );
                push(
                    if self.preferences.word_count {
                        "Hide word count"
                    } else {
                        "Show word count"
                    },
                    C::Words,
                );
                push(
                    if self.preferences.hover_help {
                        "Hide command hints"
                    } else {
                        "Show command hints"
                    },
                    C::Help,
                );
                push(
                    &format!("Preview delay    {} ms", self.preferences.compile_delay),
                    C::Delay,
                );
                push("Keyboard shortcuts…", C::Shortcuts);
                for f in crate::FORMATS {
                    push(&format!("{} preview", f.label()), C::Format(f));
                }
                push("Fit width", C::Fit);
                if self.env.hinge.is_none() {
                    push("Change split proportions", C::Resize);
                }
            }
            P::Outline => {
                for h in self.raster.headings() {
                    push(
                        &format!(
                            "{}{}    ·    p. {}",
                            "   ".repeat(h.depth.min(6)),
                            h.title,
                            h.page + 1
                        ),
                        C::Jump(h.byte),
                    );
                }
                if items.is_empty()
                    && let Some(a) = self.raster.analysis()
                {
                    for item in notum_ide::navigation::outline(a) {
                        if item.target.file == FileId(0) {
                            items.push((item.label, C::Jump(item.target.range.start)));
                        }
                    }
                }
            }
            P::Suggestions => {
                for (i, item) in self.completions().iter().enumerate() {
                    push(
                        &format!("{}    {}", item.label, item.detail),
                        C::Complete(i),
                    );
                }
            }
            P::Problems => {
                if let Some(a) = self.raster.analysis() {
                    for (i, d) in a.diagnostics.iter().enumerate() {
                        if d.primary.file != FileId(0) {
                            continue;
                        }
                        push(
                            &format!("{}    {}", d.code, d.message),
                            C::Jump(d.primary.range.start),
                        );
                        for (j, fix) in d.fixes.iter().enumerate() {
                            if fix.span.file == FileId(0) {
                                let label = if fix.replacement.is_empty() {
                                    "Remove text".into()
                                } else {
                                    format!("Replace with {}", fix.replacement)
                                };
                                push(&format!("Quick fix   {label}"), C::Fix(i, j));
                            }
                        }
                    }
                }
                if items.is_empty()
                    && let Some(error) = &self.error
                {
                    items.push((error.clone(), C::Jump(0)));
                }
            }
        }
        items
    }
}
