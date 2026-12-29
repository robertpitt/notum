//! The input belongs to the overlay, independent of the manuscript selection.
use super::*;
use gpui_kit::component::input::InputState;
use notum_analysis::SymbolKind;
use notum_diagnostics::Span;
use notum_ide::{Expansion, navigation};
use review::ROOT;

#[derive(Clone)]
enum Choice {
    Run(Cmd),
    Document(EntityId),
    Latex(latex::Selection),
    #[cfg(not(target_family = "wasm"))]
    Publication(publication::Choice),
    Go(Span),
    Reference(String),
    Issue(usize),
    Fix(usize, usize),
}
pub(super) struct Palette {
    pub(super) input: Entity<InputState>,
    scroll: ScrollHandle,
    panel: Panel,
    items: Vec<(String, Choice)>,
    current: usize,
    _input: Subscription,
}

// Accept the words of a query in any order. "line dup" finds "Duplicate lines".
fn matches(label: &str, query: &str) -> bool {
    let label = label.to_lowercase();
    query.split_whitespace().all(|word| label.contains(word))
}

impl Workspace {
    pub(super) fn show_palette(
        &mut self,
        panel: Panel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (hint, initial) = match panel {
            Panel::All => (
                "Search commands, headings or source    ·    > commands only",
                "",
            ),
            Panel::More => ("Filter actions", ""),
            Panel::Documents => ("Switch document", ""),
            Panel::Line => ("Line and column", ":"),
            Panel::Outline => ("Find a heading, caption, label or :line:column", ""),
            Panel::Insert => ("Insert a block, citation or reference", ""),
            Panel::Problems => ("Search problems and quick fixes", ""),
            Panel::Latex => ("LaTeX export · Select an option or search by name", ""),
            #[cfg(not(target_family = "wasm"))]
            Panel::Publication(step) => (step.hint(), ""),
            Panel::Export => ("Choose an output format", ""),
            #[cfg(target_family = "wasm")]
            Panel::Projects => ("Open, edit, save offline or download a project", ""),
            Panel::Tools => ("Find, navigate or change text size", ""),
        };
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(hint)
                .default_value(initial)
        });
        if !initial.is_empty() {
            input.update(cx, |i, cx| i.set_selected_range(1..1, cx));
        }
        let on_input = cx.subscribe(&input, |app, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                app.refresh_palette(cx);
            }
        });
        cx.focus_view(&input, window);
        self.palette = Some(Palette {
            input,
            panel,
            items: vec![],
            current: 0,
            scroll: ScrollHandle::new(),
            _input: on_input,
        });
        self.refresh_palette(cx);
    }

    pub(super) fn hide_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        if self.mode == Mode::Read {
            self.focus.focus(window, cx);
        } else {
            cx.focus_view(&self.editor, window);
        }
        cx.notify();
    }

    pub(super) fn refresh_palette(&mut self, cx: &mut Context<Self>) {
        let name = self.name();
        let Some(p) = &mut self.palette else {
            return;
        };
        let query = p.input.read(cx).value().trim().to_lowercase();
        let q = query.trim_start_matches('>').trim_start();
        p.items.clear();
        p.current = 0;
        p.scroll.scroll_to_item(0);
        cx.notify();
        #[cfg(not(target_family = "wasm"))]
        if let Panel::Publication(step) = p.panel {
            for (label, item) in step.choices(p.input.read(cx).value().trim()) {
                p.items.push((label, Choice::Publication(item)));
            }
            return;
        }
        if p.panel == Panel::Documents {
            if let Some(tabs) = self.tabs.upgrade() {
                for tab in &tabs.read(cx).documents {
                    let id = tab.entity_id();
                    let name = if id == cx.entity_id() {
                        name.clone()
                    } else {
                        tab.read(cx).name()
                    };
                    if matches(&name, q) {
                        p.items.push((name, Choice::Document(id)));
                    }
                }
            }
            return;
        }
        if p.panel == Panel::Latex {
            for (label, item) in self.latex.choices() {
                if matches(&label, q) {
                    p.items.push((label, Choice::Latex(item)));
                }
            }
            return;
        }
        if let Some(at) = q.strip_prefix(':') {
            if let Some(r) = &self.review
                && let Some((span, label)) = navigation::destination(&r.analysis, at)
            {
                p.items.push((label, Choice::Go(span)));
            }
            return;
        }
        for (label, cmd) in commands::list(p.panel) {
            if matches(&label, q) {
                p.items.push((label, Choice::Run(cmd)));
            }
        }
        let Some(review) = &self.review else {
            return;
        };
        let analysis = &review.analysis;
        match p.panel {
            Panel::Problems => {
                let list = &analysis.diagnostics;
                let first = self.problem_index.filter(|&i| i < list.len()).unwrap_or(0);
                for i in (first..list.len()).chain(0..first) {
                    let d = &list[i];
                    let label = format!("{:?}    {}    {}", d.severity, d.code, d.message);
                    if !matches(&label, q) {
                        continue;
                    }
                    p.items.push((label, Choice::Issue(i)));
                    for (j, fix) in d.fixes.iter().enumerate() {
                        if fix.span.file == ROOT {
                            let text = if fix.replacement.is_empty() {
                                "Delete".to_owned()
                            } else {
                                navigation::excerpt(&fix.replacement)
                            };
                            p.items
                                .push((format!("    Quick fix    {text}"), Choice::Fix(i, j)));
                        }
                    }
                }
            }
            Panel::Insert => {
                for symbol in &analysis.symbols {
                    let name = &symbol.name;
                    let (label, text) = match symbol.kind {
                        SymbolKind::Label => ("Cross-reference", format!("@ref(\"{name}\")")),
                        SymbolKind::Citation => ("Citation", format!("[@{name}]")),
                        _ => continue,
                    };
                    let label = format!("{label}    {name}");
                    if matches(&label, q) {
                        p.items.push((label, Choice::Reference(text)));
                    }
                }
            }
            Panel::All | Panel::Outline if !query.starts_with('>') => {
                for item in &review.outline {
                    if (!q.is_empty() || item.heading) && matches(&item.search, q) {
                        p.items.push((
                            format!("{}    {}", item.location, item.label),
                            Choice::Go(item.target.clone()),
                        ));
                    }
                }
                if !q.is_empty() && p.panel == Panel::All {
                    for (i, (start, _)) in review
                        .lines
                        .iter()
                        .enumerate()
                        .filter(|(_, (_, line))| line.contains(q))
                        .take(80)
                    {
                        let line =
                            navigation::excerpt(analysis.files.line(ROOT, i).unwrap_or_default());
                        p.items.push((
                            format!("{}    {line}", i + 1),
                            Choice::Go(ROOT.span(*start..*start)),
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    fn choose(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some((_, choice)) = self
            .palette
            .as_ref()
            .and_then(|p| p.items.get(index))
            .cloned()
        else {
            return;
        };
        self.hide_palette(w, cx);
        match choice {
            Choice::Document(id) => cx.emit(TabRequest::Activate(id)),
            Choice::Run(cmd) => self.run(&cmd, w, cx),
            #[cfg(not(target_family = "wasm"))]
            Choice::Publication(choice) => self.choose_publication(choice, w, cx),
            Choice::Latex(latex::Selection::Export) => {
                self.export(files::ExportTarget::Configured(self.latex), cx)
            }
            Choice::Latex(action) => {
                self.latex.select(action);
                self.show_palette(Panel::Latex, w, cx);
            }
            Choice::Go(span) => self.reveal(span, w, cx),
            Choice::Issue(i) => self.inspect(i, w, cx),
            Choice::Fix(i, j) => self.fix(i, j, w, cx),
            Choice::Reference(text) => {
                let range = self.editor.read(cx).selected_range();
                let end = text.len();
                self.apply_expansion(
                    range,
                    Expansion {
                        text,
                        stops: std::iter::once(end..end).collect(),
                    },
                    w,
                    cx,
                );
            }
        }
    }

    pub(super) fn handle_key(
        &mut self,
        e: &KeystrokeEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = e.keystroke.key.as_str();
        if let Some(p) = &mut self.palette {
            let n = p.items.len().max(1);
            let i = p.current;
            match key {
                "escape" => self.hide_palette(w, cx),
                "enter" => self.choose(i, w, cx),
                "down" => {
                    p.current = (i + 1) % n;
                    p.scroll.scroll_to_item(p.current);
                }
                "up" => {
                    p.current = (i + n - 1) % n;
                    p.scroll.scroll_to_item(p.current);
                }
                _ => return,
            }
        } else if self.sidebar.settings_open() {
            if key != "escape" {
                return;
            }
            self.close_settings(w, cx);
        } else if key == "escape" && self.focused_reading {
            self.focused_reading = false;
        } else if key == "escape" && self.sidebar.peeking() {
            self.sidebar.dismiss_peek();
        } else if !self.snippet_key(e, w, cx) {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn palette_view(
        &self,
        layout: &ui::WorkspaceLayout,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let p = self.palette.as_ref()?;

        let sheet = layout.panels == ui::PanelPresentation::Sheet;
        let top = if sheet { 0. } else { 64. };
        let list_height = (layout.toolbar_region.height - top - 64.).clamp(0., 300.);
        let block = ui::command_panel()
            .when(sheet, |el| el.w_full().max_w_full())
            .child(ui::kit::search(&p.input, "Filter commands"))
            .child(
                ui::command_list(&p.scroll)
                    .max_h(px(list_height))
                    .when(p.items.is_empty(), |el| {
                        el.child(div().p_3().text_sm().child(if p.panel == Panel::Problems {
                            "No matching problems"
                        } else {
                            "No matches"
                        }))
                    })
                    .children(p.items.iter().enumerate().map(|(i, (label, choice))| {
                        let hint = match choice {
                            Choice::Run(cmd) if !sheet => shortcuts::hint(*cmd, cx),
                            _ => None,
                        };
                        ui::command_row(i, label.clone(), hint, i == p.current, layout.density)
                            .on_click(cx.listener(move |app, _, w, cx| app.choose(i, w, cx)))
                    })),
            );
        Some(
            ui::scrim("palette")
                .pt(px(top))
                .when(sheet, |el| el.items_end())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, w, cx| {
                        cx.stop_propagation();
                        app.hide_palette(w, cx);
                    }),
                )
                .child(block)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn queries_match_words_in_any_order() {
        assert!(matches("Duplicate lines up", "line dup"));
        assert!(matches("Duplicate lines up", "duplicate lines"));
        assert!(matches("New blank document", ""));
        assert!(!matches("Duplicate lines up", "dup column"));
    }
}
