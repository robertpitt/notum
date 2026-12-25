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

impl Review {
    fn new(rope: Rope, base: PathBuf, kind: notum_svg::SourceKind) -> (Self, Vec<Diagnostic>) {
        let source = rope.to_string();
        let analysis = notum_analysis::inspect(&source, &base, kind, true);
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
        self.analysis_job = Some(cx.spawn(async move |this, cx| {
            let (review, marks) = cx
                .background_spawn(async move { Review::new(text, base, kind) })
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

    pub(super) fn footer(&self, cx: &Context<Self>) -> AnyElement {
        let state = self.editor.read(cx);
        let pos = state.cursor_position();
        let review = self.review.as_ref();
        let style = review.and_then(|r| r.analysis.style_at(ROOT, state.cursor()));
        let issues = review.map_or(0, |r| r.analysis.diagnostics.len());
        let errors = review.map_or(0, |r| r.errors);
        let issue = self
            .problem_index
            .and_then(|i| review?.analysis.diagnostics.get(i));
        let message = issue
            .map(|d| format!("{}    {}", d.code, d.message))
            .or_else(|| self.error.clone())
            .unwrap_or_default();
        div()
            .h(px(29.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .bg(rgb(0xf4f4fa))
            .border_t_1()
            .border_color(rgb(0xdadbe5))
            .text_xs()
            .text_color(rgb(0x565875))
            .child(
                Button::new("problems")
                    .xsmall()
                    .ghost()
                    .label(format!("{} errors   {} warnings", errors, issues - errors))
                    .tooltip("Show problems and fixes")
                    .on_click(
                        cx.listener(|app, _, w, cx| app.show_palette(Panel::Problems, w, cx)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(if errors > 0 || self.error.is_some() {
                        0xa72e42
                    } else {
                        0x855013
                    }))
                    .child(message),
            )
            .when(issue.is_some_and(|d| !d.fixes.is_empty()), |el| {
                el.child(
                    Button::new("quick-fix")
                        .xsmall()
                        .label("Quick fix")
                        .on_click(
                            cx.listener(|app, _, w, cx| app.show_palette(Panel::Problems, w, cx)),
                        ),
                )
            })
            .when_some(style, |el, s| {
                el.child(
                    Button::new("style")
                        .xsmall()
                        .ghost()
                        .label("Style")
                        .tooltip(s.to_owned()),
                )
            })
            .when(self.word_count, |el| {
                el.when_some(review, |el, r| el.child(format!("{} words", r.words)))
            })
            .child(
                Button::new("position")
                    .xsmall()
                    .ghost()
                    .label(format!("Ln {}, Col {}", pos.line + 1, pos.character + 1))
                    .on_click(cx.listener(|app, _, w, cx| app.show_palette(Panel::Line, w, cx))),
            )
            .when(
                self.dirty
                    && self
                        .tabs
                        .upgrade()
                        .is_some_and(|t| t.read(cx).documents.len() == 1),
                |el| {
                    el.child(
                        div()
                            .size(px(6.))
                            .rounded_full()
                            .bg(rgb(0x7757da))
                            .id("unsaved")
                            .tooltip(|w, cx| {
                                gpui_kit::component::tooltip::Tooltip::new("Unsaved changes")
                                    .build(w, cx)
                            }),
                    )
                },
            )
            .child(if self.exporting {
                "Exporting…".to_owned()
            } else {
                self.status.clone()
            })
            .into_any_element()
    }
}
