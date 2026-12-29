//! Project analysis is independent of successful layout. Stale diagnostics,
//! fixes and source targets must never apply to a newer manuscript.
use super::*;
use gpui_kit::base::input::{Diagnostic, DiagnosticSeverity};
use notum_analysis::Analysis;
use notum_diagnostics::{Encoding, FileId, Severity, Span};
use notum_ide::{Expansion, navigation};
use unicode_segmentation::UnicodeSegmentation;

pub(super) const ROOT: FileId = FileId(0);

pub(super) struct Review {
    pub analysis: Analysis,
    pub outline: Vec<navigation::Item>,
    pub lines: Vec<(usize, String)>,
    pub words: usize,
    pub errors: usize,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Summary {
    errors: usize,
    warnings: usize,
    words: usize,
}

impl Summary {
    fn new(review: &Review) -> Self {
        Self {
            errors: review.errors,
            warnings: review.analysis.diagnostics.len() - review.errors,
            words: review.words,
        }
    }

    fn problems(self) -> String {
        match (self.errors, self.warnings) {
            (0, 0) => "No problems".into(),
            (errors, 0) => count(errors, "error"),
            (0, warnings) => count(warnings, "warning"),
            (errors, warnings) => {
                format!(
                    "{}   {}",
                    count(errors, "error"),
                    count(warnings, "warning")
                )
            }
        }
    }
}

pub(super) fn count(n: usize, noun: &str) -> String {
    let digits = n.to_string();
    let mut grouped = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{grouped} {noun}{}", if n == 1 { "" } else { "s" })
}

impl Review {
    fn new(
        rope: Rope,
        base: PathBuf,
        kind: notum_svg::SourceKind,
        revisions: &document::Revisions,
    ) -> (Self, Vec<Diagnostic>) {
        let snapshot = revisions.snapshot(&rope, kind);
        let source = snapshot.source();
        let mut analysis = notum_analysis::inspect_revision(&snapshot, &base, true);
        if source.trim().is_empty() {
            // A document that has not been started is not a mistake.
            analysis
                .diagnostics
                .retain(|d| d.severity != Severity::Error);
        }
        let errors = analysis
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count();
        let marks = analysis
            .diagnostics
            .iter()
            .filter(|d| d.primary.file == ROOT)
            .map(|d| {
                let span = &d.primary.range;
                let severity = match d.severity {
                    Severity::Error => DiagnosticSeverity::Error,
                    Severity::Warning => DiagnosticSeverity::Warning,
                    Severity::Information => DiagnosticSeverity::Info,
                    Severity::Hint => DiagnosticSeverity::Hint,
                };
                Diagnostic::new(
                    rope.offset_to_position(span.start)..rope.offset_to_position(span.end),
                    d.message.clone(),
                )
                .with_code(d.code)
                .with_severity(severity)
            })
            .collect();
        let outline = navigation::outline(&analysis);
        let words = source.unicode_words().count();
        let mut at = 0;
        let lines = source
            .split_inclusive('\n')
            .map(|line| {
                let start = at;
                at += line.len();
                (start, line.to_lowercase())
            })
            .collect();
        (
            Self {
                analysis,
                outline,
                lines,
                words,
                errors,
            },
            marks,
        )
    }
}

impl Workspace {
    pub(super) fn analyze(
        &mut self,
        text: Rope,
        base: PathBuf,
        kind: notum_svg::SourceKind,
        cx: &mut Context<Self>,
    ) {
        let id = self.revision;
        // Keep lint, palette indexing and word counting off the critical
        // path. A delayed preview has already waited for a pause in typing.
        let wait_for_pause = self.compile_delay == 0 && id != 0;
        let revisions = self.revisions.clone();
        self.analysis_job = Some(cx.spawn(async move |this, cx| {
            if wait_for_pause {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
            }
            let (review, marks) = cx
                .background_spawn(async move { Review::new(text, base, kind, &revisions) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.revision != id {
                    return;
                }
                app.editor.update(cx, |state, cx| {
                    let rope = state.text().clone();
                    if let Some(set) = state.diagnostics_mut() {
                        set.reset(&rope);
                        set.extend(marks);
                    }
                    cx.notify();
                });
                app.summary = Summary::new(&review);
                app.review = Some(review);
                app.report_layout_error(cx);
                app.refresh_palette(cx);
                cx.notify();
            });
        }));
    }

    // Layout or asset errors can arrive before or after the language worker.
    // Only report a fallback issue when analysis has no better explanation.
    pub(super) fn report_layout_error(&mut self, cx: &mut Context<Self>) {
        let (Some(message), Some(review)) = (&self.layout_error, &mut self.review) else {
            return;
        };
        if review.errors != 0 {
            return;
        }
        let (at, reason) = notum_analysis::compiler_location(&review.analysis.files, message)
            .unwrap_or((0, message.as_str()));
        review
            .analysis
            .diagnostics
            .push(notum_diagnostics::Diagnostic::error(
                "F0801",
                ROOT,
                at..at,
                reason,
            ));
        review.errors = 1;
        self.summary = Summary::new(review);
        self.editor.update(cx, |state, cx| {
            let pos = state.text().offset_to_position(at);
            if let Some(set) = state.diagnostics_mut() {
                set.extend([Diagnostic::new(pos..pos, reason.to_owned())
                    .with_code("F0801")
                    .with_severity(DiagnosticSeverity::Error)]);
            }
            cx.notify();
        });
        self.refresh_palette(cx);
    }

    pub(super) fn reveal(&mut self, target: Span, window: &mut Window, cx: &mut Context<Self>) {
        if target.file != ROOT {
            if let Some(a) = self.review.as_ref().map(|r| &r.analysis)
                && let Some(position) =
                    a.files
                        .position(target.file, target.range.start, Encoding::Scalar)
                && let Some(path) = a.files.path(target.file)
            {
                let excerpt = (position.line.saturating_sub(3)..=position.line + 3)
                    .filter_map(|n| {
                        let line = a.files.line(target.file, n)?;
                        Some(format!(
                            "{} {:4}    {}",
                            if n == position.line { "›" } else { " " },
                            n + 1,
                            navigation::excerpt(line)
                        ))
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let title = format!(
                    "{}   ·   {} ∶ {}",
                    path.display(),
                    position.line + 1,
                    position.column + 1
                );
                let _choice =
                    window.prompt(PromptLevel::Info, &title, Some(&excerpt), &["Close"], cx);
            }
            return;
        }
        if self.mode == Mode::Read {
            self.set_mode(Mode::Split, window, cx);
        }
        let byte = target.range.start;
        self.editor.update(cx, |state, cx| {
            let position = state.text().offset_to_position(byte);
            state.unfold_at(position, cx);
            state.set_cursor_position(position, window, cx);
            if !target.range.is_empty() {
                state.set_selected_range(target.range, cx);
            }
            sync::center_source(state, byte, cx);
        });
        cx.focus_view(&self.editor, window);
        self.snap_source(byte, cx);
    }

    pub(super) fn definition(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = &self.review else {
            return;
        };
        let a = &review.analysis;
        if let Some(span) = a
            .definition_at(ROOT, at)
            .or_else(|| a.definition_at(ROOT, at.checked_sub(1)?))
        {
            self.reveal(span.clone(), window, cx);
        } else {
            self.status = "No definition at cursor".into();
            cx.notify();
        }
    }

    pub(super) fn problem(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = &self.review else {
            return;
        };
        let list = &review.analysis.diagnostics;
        if list.is_empty() {
            return;
        }
        let index = self.problem_index.map_or_else(
            || if back { list.len() - 1 } else { 0 },
            |i| {
                if back {
                    (i + list.len() - 1) % list.len()
                } else {
                    (i + 1) % list.len()
                }
            },
        );
        self.inspect(index, window, cx);
    }

    pub(super) fn inspect(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self
            .review
            .as_ref()
            .and_then(|r| r.analysis.diagnostics.get(i))
        {
            self.problem_index = Some(i);
            self.reveal(d.primary.clone(), window, cx);
            cx.notify();
        }
    }

    pub(super) fn fix(&mut self, i: usize, j: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(fix) = self
            .review
            .as_ref()
            .and_then(|r| r.analysis.diagnostics.get(i))
            .and_then(|d| d.fixes.get(j))
            .filter(|f| f.span.file == ROOT)
        else {
            return;
        };
        let end = fix.replacement.len();
        let edit = Expansion {
            text: fix.replacement.clone(),
            stops: std::iter::once(end..end).collect(),
        };
        self.problem_index = None;
        self.apply_expansion(fix.span.range.clone(), edit, window, cx);
    }

    pub(super) fn touch_status(&self, layout: &ui::WorkspaceLayout, cx: &Context<Self>) -> Div {
        let issues = self.summary.errors + self.summary.warnings;
        let problems = issues > 0 || self.error.is_some();
        let detail = if issues > 0 {
            count(issues, "issue")
        } else if self.error.is_some() {
            "Preview error".to_owned()
        } else {
            count(self.summary.words, "word")
        };
        let panel = if problems {
            Panel::Problems
        } else {
            Panel::Outline
        };
        let header = ui::TouchHeader::resolve(
            layout.toolbar_region.width,
            self.dirty,
            self.can_focus_reading(cx),
            problems,
            self.mode == Mode::Write && self.word_count,
        );
        ui::workspace_status(layout)
            .when(header.documents, |bar| {
                bar.child(self.header_action(layout, ui::ToolbarAction::Documents, cx))
            })
            .child(
                ui::document_name(self.name(), self.dirty)
                    .role(Role::Button)
                    .aria_label("Documents")
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(if self.dirty {
                        color::ACCENT
                    } else {
                        color::INK
                    }))
                    .on_click(
                        cx.listener(|app, _, w, cx| app.show_palette(Panel::Documents, w, cx)),
                    ),
            )
            .when(header.detail, |bar| {
                bar.child(
                    div()
                        .id("document-detail")
                        .max_w(px(104.))
                        .flex()
                        .items_center()
                        .h_full()
                        .px(px(6.))
                        .role(Role::Button)
                        .flex_none()
                        .aria_label(if problems { "Problems" } else { "Outline" })
                        .text_color(rgb(if problems {
                            color::ERROR
                        } else {
                            color::SUBTLE
                        }))
                        .child(div().truncate().child(detail))
                        .on_click(cx.listener(move |app, _, w, cx| app.show_palette(panel, w, cx))),
                )
            })
            .when(header.save, |bar| {
                bar.child(self.header_action(layout, ui::ToolbarAction::Save, cx))
            })
            .when(header.focus, |bar| {
                bar.child(self.reading_focus(layout.density, cx))
            })
            .child(self.header_action(layout, ui::ToolbarAction::Help, cx))
            .child(self.header_action(layout, ui::ToolbarAction::More, cx))
    }

    pub(super) fn footer(&self, layout: &ui::WorkspaceLayout, cx: &Context<Self>) -> AnyElement {
        let state = self.editor.read(cx);
        let pos = state.cursor_position();
        let review = self.review.as_ref();
        let style = review.and_then(|r| r.analysis.style_at(ROOT, state.cursor()));
        let summary = self.summary;
        let issue = self
            .problem_index
            .and_then(|i| review?.analysis.diagnostics.get(i));
        let message = issue
            .map(|d| format!("{}    {}", d.code, d.message))
            .or_else(|| self.error.clone())
            .unwrap_or_default();
        if !responsive::expanded(layout) {
            let failed = summary.errors > 0 || self.error.is_some();
            let status = if message.is_empty() {
                self.status.clone()
            } else {
                message
            };
            return ui::status_bar()
                .child(
                    ui::icon_button("sidebar", "Toggle sidebar", Tone::Plain, layout.density)
                        .child(ui::Icon::Menu.paint(color::INK))
                        .on_click(cx.listener(|app, _, _, cx| app.toggle_sidebar(cx))),
                )
                .child(div().flex_1().min_w_0().truncate().child(self.name()))
                .child(
                    ui::action("problems", status, Tone::Plain, layout.density)
                        .min_w_0()
                        .max_w(relative(0.5))
                        .truncate()
                        .when(failed, |el| el.text_color(rgb(color::ERROR)))
                        .on_click(
                            cx.listener(|app, _, w, cx| app.show_palette(Panel::Problems, w, cx)),
                        ),
                )
                .into_any_element();
        }
        ui::status_bar()
            .child(
                ui::kit::quiet_action("problems")
                    .label(summary.problems())
                    .tooltip("Show problems and fixes")
                    .on_click(
                        cx.listener(|app, _, w, cx| app.show_palette(Panel::Problems, w, cx)),
                    ),
            )
            .child(ui::status_message(
                message,
                summary.errors > 0 || self.error.is_some(),
            ))
            .when(issue.is_some_and(|d| !d.fixes.is_empty()), |el| {
                el.child(
                    ui::action("quick-fix", "Quick fix", Tone::Primary, Compact)
                        .h(px(22.))
                        .text_xs()
                        .on_click(
                            cx.listener(|app, _, w, cx| app.show_palette(Panel::Problems, w, cx)),
                        ),
                )
            })
            .when_some(style, |el, s| {
                el.child(
                    ui::kit::quiet_action("style")
                        .label("Style")
                        .tooltip(s.to_owned()),
                )
            })
            .when(self.word_count, |el| el.child(count(summary.words, "word")))
            .child(
                ui::kit::quiet_action("position")
                    .label(format!("Ln {}, Col {}", pos.line + 1, pos.character + 1))
                    .on_click(cx.listener(|app, _, w, cx| app.show_palette(Panel::Line, w, cx))),
            )
            .child(ui::build_status(if self.exporting {
                "Exporting…".to_owned()
            } else {
                self.status.clone()
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Review, Rope, Summary, count};

    #[test]
    fn a_blank_document_reports_no_errors() {
        for kind in [
            notum_svg::SourceKind::Notum,
            notum_svg::SourceKind::Markdown,
        ] {
            for (text, clean) in [("", true), ("\n  \n", true), ("@sectoin { Two }", false)] {
                let (review, _) =
                    Review::new(Rope::from(text), ".".into(), kind, &Default::default());
                let expected = clean || kind == notum_svg::SourceKind::Markdown;
                assert_eq!(review.errors == 0, expected, "{kind:?} {text:?}");
            }
        }
    }

    #[test]
    fn status_counts_read_naturally() {
        assert_eq!(count(0, "word"), "0 words");
        assert_eq!(count(1, "page"), "1 page");
        assert_eq!(count(999, "word"), "999 words");
        assert_eq!(count(11504, "word"), "11,504 words");
        assert_eq!(count(1234567, "word"), "1,234,567 words");
        let label = |errors, warnings| {
            Summary {
                errors,
                warnings,
                words: 0,
            }
            .problems()
        };
        assert_eq!(label(0, 0), "No problems");
        assert_eq!(label(1, 0), "1 error");
        assert_eq!(label(0, 2), "2 warnings");
        assert_eq!(label(2, 1), "2 errors   1 warning");
    }
}
