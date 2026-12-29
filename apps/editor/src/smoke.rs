//! Native check using a disposable in-memory Kitchen Sync document.
use super::*;
use std::time::Instant;

const BAD: &str = "@unknown\n";
const PREVIEW_EDITS: usize = 20;

/// Exercise the installed editor and its font resources without a window server.
pub(super) fn headless() -> notum_svg::Result<()> {
    let (jobs, results) = document::worker(Default::default());
    let compile = |id, text: &str| -> notum_svg::Result<_> {
        jobs.send_blocking(Revision {
            id,
            kind: notum_svg::SourceKind::Notum,
            text: Rope::from(text),
            base: ".".into(),
        })?;
        let build = results.recv_blocking()?;
        assert_eq!(build.revision, id);
        Ok(build.result)
    };
    let first = compile(0, EXAMPLE)??;
    assert!(!first.rows.is_empty() && !first.headings.is_empty());
    let image = notum_svg::render(first.pages[0].svg.as_bytes())?;
    assert!(image.pixels().iter().any(|p| p.red() < 255));
    assert!(compile(1, BAD)?.is_err());
    let restored = compile(2, EXAMPLE)??;
    assert_eq!(restored.rows, first.rows);
    assert_eq!(restored.pages.len(), first.pages.len());
    for (before, after) in first.pages.iter().zip(&restored.pages) {
        assert_eq!(before.svg, after.svg);
    }
    println!(
        "Notum editor preview recovered all {} pages",
        first.pages.len()
    );
    Ok(())
}

pub(super) fn start(cx: &mut App) {
    let opened = gpui_kit::open_window(TitleBar::window_options(), cx, |window, cx| {
        cx.new(|cx| Tabs::new(None, EXAMPLE.to_owned(), 3, window, cx))
    });
    cx.activate(true);
    cx.spawn(async move |cx| {
        let (window, tabs) = opened.await.expect("open GPUI test window");
        let workspace = cx.update(|cx| tabs.read(cx).current().clone());
        exercise(window, workspace, cx).await;
        cx.update(|app| app.quit());
    })
    .detach();
}

async fn exercise(handle: AnyWindowHandle, workspace: Entity<Workspace>, cx: &mut AsyncApp) {
    // An extracted application has no source checkout to browse.
    let examples = tempfile::tempdir().expect("create Explorer fixtures");
    for (name, source) in [
        ("fold.notum", include_str!("../../../examples/fold.notum")),
        (
            "graphics.notum",
            include_str!("../../../examples/graphics.notum"),
        ),
    ] {
        std::fs::write(examples.path().join(name), source).expect("write Explorer fixture");
    }
    let key = |cx: &mut AsyncApp, binding: &'static str| {
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::KeyDown(KeyDownEvent {
                        keystroke: Keystroke::parse(binding).unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    }),
                    cx,
                );
            })
            .unwrap();
    };
    let run = |cx: &mut AsyncApp, cmd: Cmd| {
        handle
            .update(cx, |_, w, cx| {
                workspace.update(cx, |app, cx| app.run(&cmd, w, cx))
            })
            .unwrap();
    };
    let tabs = cx.update(|cx| workspace.read(cx).tabs.upgrade().unwrap());
    let mut single_top = px(0.);
    let mut first_sheet = Size::<Pixels>::default();
    let mut sheet_formats = preview::FORMATS
        .into_iter()
        .filter(|f| *f != preview::Format::Html);
    let mut sheet_index = 0;
    let explorer_point = |cx: &mut AsyncApp, name: &str| {
        cx.update(|cx| tabs.read(cx).current().read(cx).explorer_point(name))
    };
    let reload_path = examples.path().join("draft #1 α.notum");
    let drop_manuscript = |cx: &mut AsyncApp| {
        handle
            .update(cx, |_, window, cx| {
                let position = point(px(180.), px(180.));
                let paths = ExternalPaths([reload_path.clone()].into_iter().collect());
                for event in [
                    FileDropEvent::Entered { position, paths },
                    FileDropEvent::Pending { position },
                    FileDropEvent::Submit { position },
                    FileDropEvent::Ended,
                ] {
                    window.dispatch_event(PlatformInput::FileDrop(event), cx);
                }
            })
            .unwrap();
    };
    let mut dirty_since = None;
    let mut stage = 0;
    let at = EXAMPLE.find("Colour & spacing").unwrap();
    let mouse = |cx: &mut AsyncApp, position, modifiers: Modifiers| {
        handle
            .update(cx, |_, window, cx| {
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        ..Default::default()
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        modifiers,
                        click_count: 1,
                        position,
                        ..Default::default()
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        modifiers,
                        click_count: 1,
                        position,
                    }),
                    cx,
                );
            })
            .unwrap();
    };
    let start = Instant::now();
    let click = |cx: &mut AsyncApp, p| mouse(cx, p, Modifiers::default());
    let editor = cx.update(|cx| workspace.read(cx).editor.clone());
    // Layout must run even when another window covers the test window and
    // AppKit suspends its display link. No swap or display timing is measured.
    let draw = |cx: &mut AsyncApp| {
        handle
            .update(cx, |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
    };
    let edit = |cx: &mut AsyncApp, range, text: &str| {
        handle
            .update(cx, |_, window, cx| {
                editor.update(cx, |state, cx| {
                    state.replace_text_in_range(Some(range), text, window, cx);
                });
            })
            .unwrap();
    };
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
        draw(cx);
        let (ready, error, status, fold) = cx.update(|cx| {
            let app = workspace.read(cx);
            (
                app.preview.read(cx).first_page_ready(),
                app.error.is_some(),
                app.status.clone(),
                editor.read(cx).fold_candidates().first().copied(),
            )
        });
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "GPUI smoke test stalled during step {stage}, {status}, first page ready {ready}"
        );
        if !ready && stage < 6 {
            continue;
        }
        match stage {
            0 if let Some(fold) = fold => {
                use gpui_kit::component::input::GutterColumn;
                let arrow = cx
                    .update(|cx| {
                        let ed = editor.read(cx);
                        let y = ed.row_bounds(fold.start_line)?.center().y;
                        let x = ed.input_bounds().left();
                        (-90..120).find_map(|dx| {
                            let p = point(x + px(dx as f32), y);
                            matches!(
                                ed.hit_test(p)?.area,
                                InputHitArea::Gutter {
                                    column: Some(GutterColumn::FoldIcons),
                                    ..
                                }
                            )
                            .then_some(p)
                        })
                    })
                    .expect("visible fold gutter");
                for collapse in [true, false] {
                    mouse(
                        cx,
                        arrow,
                        Modifiers {
                            platform: cfg!(target_os = "macos"),
                            control: !cfg!(target_os = "macos"),
                            ..Default::default()
                        },
                    );
                    draw(cx);
                    cx.update(|cx| {
                        let ed = editor.read(cx);
                        let map = ed.display_map();
                        assert_eq!(map.is_folded_at(fold.start_line), collapse, "gutter fold");
                        assert_eq!(map.folded_ranges().len() > 1, collapse, "fold peers");
                    });
                }
                cx.update(|cx| {
                    editor.update(cx, |state, cx| {
                        assert!(state.set_folded(fold.start_line, true, cx));
                    })
                });
            }
            1 => {
                cx.update(|cx| editor.update(cx, |state, cx| state.unfold_all(cx)));
                edit(cx, 0..0, BAD);
            }
            2 if error => {
                cx.update(|cx| {
                    workspace.update(cx, |app, cx| {
                        assert!(!app.snap_source(at, cx));
                        assert!(app.dirty, "an edit is unsaved");
                    })
                });
                edit(cx, 0..BAD.len(), "");
            }
            3 if !error && status.contains("page") && fold.is_some() => {
                // Source drawing can finish while the previous image is
                // still visible. Require a changed page and its fresh tile.
                let title = EXAMPLE[..EXAMPLE.find("Kitchen Sync }").unwrap()]
                    .encode_utf16()
                    .count();
                let mut previews = Vec::with_capacity(PREVIEW_EDITS);
                for n in 0..PREVIEW_EDITS {
                    let previous = cx.update(|cx| workspace.read(cx).pages[0].clone());
                    let began = Instant::now();
                    edit(cx, title..title + n % 2, if n % 2 == 0 { "z" } else { "" });
                    draw(cx);
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(1))
                            .await;
                        if cx.update(|cx| {
                            let doc = workspace.read(cx);
                            doc.mapped_revision == Some(doc.revision)
                                && doc.pages[0] != previous
                                && doc.preview.read(cx).first_page_current()
                        }) {
                            break;
                        }
                        assert!(began.elapsed() < Duration::from_secs(5), "stale preview");
                    }
                    draw(cx);
                    previews.push(began.elapsed());
                }
                previews.sort();
                let mid = PREVIEW_EDITS / 2;
                println!(
                    "{PREVIEW_EDITS} edits through updated first-page draw, median {:?}, p95 {:?}",
                    (previews[mid - 1] + previews[mid]) / 2,
                    previews[PREVIEW_EDITS * 95 / 100 - 1]
                );
                // EntityInputHandler takes a UTF-16 position within the drawing.
                let at = EXAMPLE[..EXAMPLE.find("@rect((387,0)").unwrap()]
                    .encode_utf16()
                    .count();
                let mut samples = Vec::new();
                for n in 0..120 {
                    cx.background_executor()
                        .timer(Duration::from_millis(5))
                        .await;
                    let start = Instant::now();
                    if n % 2 == 0 {
                        edit(cx, at..at, "x");
                    } else {
                        edit(cx, at..at + 1, "");
                    }
                    draw(cx);
                    samples.push(start.elapsed());
                }
                samples.sort();
                println!(
                    "120 GPUI edits with layout and draw, median {:?}, p95 {:?}, max {:?}",
                    samples[59], samples[113], samples[119]
                );
            }
            4 if !error && status.contains("page") && fold.is_some() => {
                if !cx.update(|cx| workspace.read(cx).preview.read(cx).first_page_current()) {
                    continue;
                }
                cx.update(|cx| {
                    let doc = workspace.read(cx);
                    assert_eq!(doc.revision, 122 + PREVIEW_EDITS as u64);
                    assert_eq!(doc.mapped_revision, Some(doc.revision));
                    assert!(!doc.dirty, "nothing left to save");
                    assert_eq!(editor.read(cx).text().to_string(), EXAMPLE);
                });
                #[cfg(target_os = "macos")]
                cx.update(|cx| {
                    workspace
                        .read(cx)
                        .preview
                        .clone()
                        .update(cx, |view, cx| view.toggle_format(cx))
                });
                handle
                    .update(cx, |_, window, cx| {
                        editor.update(cx, |state, cx| {
                            let pos = state.text().offset_to_position(at);
                            state.set_cursor_position(pos, window, cx);
                        })
                    })
                    .unwrap();
            }
            5 => {
                let source_point = cx.update(|cx| {
                    let state = editor.read(cx);
                    let row = state.text().offset_to_position(at).line as usize;
                    let y = state.row_bounds(row)?.center().y;
                    let bounds = state.input_bounds();
                    (0..f32::from(bounds.size.width) as usize)
                        .step_by(2)
                        .find_map(|x| {
                            let p = point(bounds.left() + px(x as f32), y);
                            let InputHitArea::Text { offset, .. } = state.hit_test(p)?.area else {
                                return None;
                            };
                            (offset == at + 2).then_some(p)
                        })
                });
                let Some(p) = source_point else {
                    continue;
                };
                click(cx, p);
            }
            6 => {
                let result = cx.update(|cx| {
                    let view = workspace.read(cx).preview.read(cx);
                    let row = view
                        .highlight
                        .as_ref()
                        .expect("source click should mark the preview");
                    assert!(row.page > 1 && row.span.contains(&at));
                    Some((view.highlight_center()?, row.span.start))
                });
                let Some((target, byte)) = result else {
                    continue;
                };
                click(cx, target);
                cx.update(|cx| {
                    assert_eq!(
                        editor.read(cx).cursor(),
                        byte,
                        "preview click should move the caret"
                    )
                });
            }
            7 => {
                cx.update(|cx| {
                    let state = editor.read(cx);
                    let row = state.cursor_position().line as usize;
                    assert!(
                        state
                            .input_bounds()
                            .contains(&state.row_bounds(row).unwrap().center())
                    );
                });
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-k"
                    } else {
                        "ctrl-k"
                    },
                );
            }
            8 => {
                handle
                    .update(cx, |_, w, cx| {
                        let input = workspace
                            .read(cx)
                            .palette
                            .as_ref()
                            .expect("palette opened")
                            .input
                            .clone();
                        assert!(input.read(cx).focus_handle(cx).is_focused(w));
                        input.update(cx, |state, cx| {
                            state.replace_text_in_range(None, ">show explorer", w, cx)
                        });
                    })
                    .unwrap();
            }
            9 => {
                key(cx, "enter");
                cx.update(|cx| {
                    assert!(
                        workspace.read(cx).palette.is_none(),
                        "palette did not close"
                    );
                    assert_eq!(editor.read(cx).text().to_string(), EXAMPLE);
                });
            }
            10 => run(cx, Cmd::Outline),
            11 => key(
                cx,
                if cfg!(target_os = "macos") {
                    "cmd-,"
                } else {
                    "ctrl-,"
                },
            ),
            12 => {
                assert!(cx.update(|cx| workspace.read(cx).sidebar.settings_open()));
                // Click the back row in the sidebar beneath the title bar.
                click(cx, point(px(94.), px(73.)));
                draw(cx);
                assert!(
                    !cx.update(|cx| workspace.read(cx).sidebar.settings_open()),
                    "sidebar back row"
                );
                run(cx, Cmd::Shortcuts);
                draw(cx);
                handle
                    .update(cx, |_, w, cx| {
                        workspace.update(cx, |app, cx| {
                            app.start_recording(shortcuts::Capture::Lookup, w, cx)
                        })
                    })
                    .unwrap();
                draw(cx);
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-b"
                    } else {
                        "ctrl-b"
                    },
                );
                draw(cx);
                cx.update(|cx| {
                    let app = workspace.read(cx);
                    assert!(app.sidebar.settings_open());
                    assert_eq!(
                        app.shortcuts.filter.read(cx).value().trim_matches('"'),
                        shortcuts::hint(Cmd::Sidebar, cx).unwrap().as_str()
                    );
                    assert!(app.shortcuts.scroll.bounds_for_item(0).is_some());
                    assert!(app.shortcuts.scroll.bounds_for_item(1).is_none());
                });
                handle
                    .update(cx, |_, w, cx| {
                        workspace.update(cx, |app, cx| {
                            app.start_recording(
                                shortcuts::Capture::Assign(Cmd::Emphasis("**")),
                                w,
                                cx,
                            )
                        })
                    })
                    .unwrap();
                draw(cx);
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-b"
                    } else {
                        "ctrl-b"
                    },
                );
                draw(cx);
                cx.update(|cx| {
                    workspace.update(cx, |app, cx| {
                        let sidebar = shortcuts::hint(Cmd::Sidebar, cx);
                        let bold = shortcuts::hint(Cmd::Emphasis("**"), cx);
                        app.shortcuts.confirm_swap(cx);
                        assert_eq!(shortcuts::hint(Cmd::Emphasis("**"), cx), sidebar);
                        assert_eq!(shortcuts::hint(Cmd::Sidebar, cx), bold);
                        shortcuts::change(&[], cx).unwrap();
                    })
                });
                draw(cx);
                let record = |cx: &mut AsyncApp| {
                    handle
                        .update(cx, |_, w, cx| {
                            let filter = workspace.read(cx).shortcuts.filter.clone();
                            filter
                                .update(cx, |field, cx| field.set_value("unlink scrolling", w, cx));
                        })
                        .unwrap();
                    draw(cx);
                    let button = cx.update(|cx| {
                        let list = &workspace.read(cx).shortcuts.scroll;
                        assert!(list.bounds().size.height > px(60.));
                        assert!(list.bounds_for_item(1).is_none(), "filtered to one command");
                        let row = list.bounds_for_item(0).expect("link row");
                        point(row.right() - px(48.), row.center().y)
                    });
                    click(cx, button);
                    draw(cx);
                    assert_eq!(
                        cx.update(|cx| workspace.read(cx).shortcuts.recording.get()),
                        Some(shortcuts::Capture::Assign(Cmd::Link))
                    );
                };
                record(cx);
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-k"
                    } else {
                        "ctrl-k"
                    },
                );
                draw(cx);
                cx.update(|cx| {
                    let app = workspace.read(cx);
                    assert!(app.palette.is_none() && app.sidebar.settings_open());
                    assert_eq!(
                        app.shortcuts.recording.get(),
                        Some(shortcuts::Capture::Assign(Cmd::Link)),
                        "reject duplicate"
                    );
                });
                key(cx, "f6");
                draw(cx);
                cx.update(|cx| {
                    assert_eq!(
                        shortcuts::hint(Cmd::Link, cx).unwrap().to_ascii_lowercase(),
                        "f6"
                    );
                    assert!(!workspace.read(cx).linked_scroll);
                });
                key(cx, "escape");
                draw(cx);
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-shift-l"
                    } else {
                        "ctrl-shift-l"
                    },
                );
                assert!(
                    !cx.update(|cx| workspace.read(cx).linked_scroll),
                    "old key retired"
                );
                key(cx, "f6");
                assert!(cx.update(|cx| workspace.read(cx).linked_scroll), "new key");
                key(cx, "f6");
                run(cx, Cmd::Shortcuts);
                draw(cx);
                record(cx);
                key(cx, "backspace");
                draw(cx);
                cx.update(|cx| {
                    assert!(shortcuts::hint(Cmd::Link, cx).is_none());
                    shortcuts::change(&[], cx).unwrap();
                    assert!(
                        cx.key_bindings()
                            .borrow()
                            .bindings()
                            .any(|key| key.action().partial_eq(&commands::System::Quit)),
                        "remapping keeps the platform shortcuts"
                    );
                });
                key(cx, "escape");
            }
            13 => {
                assert!(!cx.update(|cx| workspace.read(cx).sidebar.settings_open()));
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-shift-l"
                    } else {
                        "ctrl-shift-l"
                    },
                );
            }
            14 => {
                assert!(cx.update(|cx| workspace.read(cx).linked_scroll));
                check_linked_motion(handle, &workspace, cx);
                // Rebuild the mapping at a different scale and display-map
                // version, near the long drawing with the coral swatch.
                run(cx, Cmd::Link);
                cx.update(|cx| {
                    workspace
                        .read(cx)
                        .preview
                        .clone()
                        .update(cx, |v, cx| v.set_zoom(1.25, cx));
                    editor.update(cx, |ed, cx| {
                        assert!(ed.set_folded(fold.unwrap().start_line, true, cx));
                        sync::center_source(ed, EXAMPLE.find("@rect((387,0)").unwrap(), cx);
                    });
                });
                draw(cx);
                run(cx, Cmd::Link);
                draw(cx);
                check_linked_motion(handle, &workspace, cx);
                run(cx, Cmd::Link);
                cx.update(|cx| {
                    workspace
                        .read(cx)
                        .preview
                        .clone()
                        .update(cx, |v, cx| v.set_zoom(1., cx));
                    editor.update(cx, |ed, cx| ed.unfold_all(cx));
                });
                run(cx, Cmd::Find(true));
            }
            15 => {
                assert!(cx.update(|cx| editor.read(cx).search_session().replace_mode));
                cx.update(|cx| editor.update(cx, |state, cx| state.close_search(cx)));
                run(cx, Cmd::Insert(0));
            }
            16 => {
                assert_eq!(
                    cx.update(|cx| editor.read(cx).selected_text().to_string()),
                    "Link text"
                );
                key(cx, "tab");
            }
            17 => {
                assert_eq!(
                    cx.update(|cx| editor.read(cx).selected_text().to_string()),
                    "https://example.org"
                );
                key(cx, "shift-tab");
            }
            18 => {
                assert_eq!(
                    cx.update(|cx| editor.read(cx).selected_text().to_string()),
                    "Link text"
                );
                key(cx, "escape");
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-z"
                    } else {
                        "ctrl-z"
                    },
                );
            }
            19 if !error && status.contains("page") => {
                cx.update(|cx| {
                    assert_eq!(editor.read(cx).text().to_string(), EXAMPLE, "snippet undo")
                });
                run(cx, Cmd::Format(preview::Format::Png));
                cx.update(|cx| {
                    workspace
                        .read(cx)
                        .preview
                        .clone()
                        .update(cx, |view, cx| view.jump(0, cx))
                });
            }
            20 if ready => {
                #[cfg(target_os = "macos")]
                run(cx, Cmd::Format(preview::Format::Html));
            }
            21 => {
                #[cfg(target_os = "macos")]
                if !cx.update(|cx| workspace.read(cx).preview.read(cx).article_ready()) {
                    continue;
                }
                run(cx, Cmd::Format(preview::Format::Svg));
                edit(
                    cx,
                    0..EXAMPLE.encode_utf16().count(),
                    "// Text 😀.\n@sectoin { Two }",
                );
            }
            22 if error => {
                let Some(i) = cx.update(|cx| {
                    workspace
                        .read(cx)
                        .review
                        .as_ref()?
                        .analysis
                        .diagnostics
                        .iter()
                        .position(|d| d.code == "F0201")
                }) else {
                    continue;
                };
                handle
                    .update(cx, |_, w, cx| {
                        workspace.update(cx, |app, cx| app.fix(i, 0, w, cx))
                    })
                    .unwrap();
            }
            23 if !error && status.contains("page") => {
                // The emoji also exercises a non-BMP codepoint before the fix.
                // Keep it in a comment so rendering needs no emoji font.

                let correct = "// Text 😀.\n@section { Two }";
                assert_eq!(cx.update(|cx| editor.read(cx).text().to_string()), correct);
                edit(cx, 0..correct.encode_utf16().count(), EXAMPLE);
            }
            24 if !error && status.contains("page") && ready => {
                assert_eq!(cx.update(|cx| editor.read(cx).text().to_string()), EXAMPLE);
                cx.update(|cx| editor.update(cx, |ed, cx| ed.set_selected_range(0..0, cx)));
                draw(cx);
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-/"
                    } else {
                        "ctrl-/"
                    },
                );
                assert!(
                    cx.update(|cx| editor
                        .read(cx)
                        .text()
                        .to_string()
                        .starts_with("Kitchen Sync")),
                    "toggle comment"
                );
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-z"
                    } else {
                        "ctrl-z"
                    },
                );
                assert!(
                    cx.update(|cx| editor.read(cx).text() == EXAMPLE),
                    "line command undo"
                );
                run(cx, Cmd::Explorer);
                draw(cx);
                let pinned = cx.update(|cx| editor.read(cx).input_bounds().left());
                let toggle = if cfg!(target_os = "macos") {
                    "cmd-b"
                } else {
                    "ctrl-b"
                };
                key(cx, toggle);
                draw(cx);
                assert!(
                    cx.update(|cx| editor.read(cx).input_bounds().left()) < pinned,
                    "collapse sidebar"
                );
                key(cx, toggle);
                draw(cx);
                assert_eq!(
                    cx.update(|cx| editor.read(cx).input_bounds().left()),
                    pinned,
                    "restore sidebar"
                );
                assert!(cx.update(|cx| editor.read(cx).text() == EXAMPLE));
                single_top = cx.update(|cx| editor.read(cx).input_bounds().top());
                cx.update(|cx| editor.update(cx, |ed, cx| ed.set_selected_range(3..10, cx)));
                let folder = examples.path().to_owned();
                cx.update(|cx| workspace.update(cx, |app, cx| app.open_folder(folder, cx)));
            }
            25 => {
                let Some(p) = explorer_point(cx, "fold.notum") else {
                    continue;
                };
                click(cx, p);
            }
            26 if cx.update(|cx| tabs.read(cx).documents.len() == 2) => {
                cx.update(|cx| {
                    let root = tabs.read(cx);
                    assert_eq!(cx.windows().len(), 1);
                    let doc = root.current().read(cx);
                    assert_eq!(doc.name(), "fold.notum");
                    assert_eq!(
                        doc.editor.read(cx).input_bounds().top(),
                        single_top + px(29.)
                    );
                });
                let p = explorer_point(cx, "graphics.notum").expect("preserved Explorer");
                click(cx, p);
            }
            27 if cx.update(|cx| tabs.read(cx).documents.len() == 3) => {
                let first = cx.update(|cx| {
                    let root = tabs.read(cx);
                    assert_eq!(root.current().read(cx).name(), "graphics.notum");
                    root.scroll.bounds_for_item(0).unwrap().center()
                });
                click(cx, first);
                draw(cx);
                cx.update(|cx| {
                    assert_eq!(tabs.read(cx).current(), &workspace);
                    assert_eq!(editor.read(cx).selected_range(), 3..10);
                    assert!(!workspace.read(cx).dirty);
                    assert_eq!(editor.read(cx).text(), EXAMPLE);
                });
                let p = explorer_point(cx, "fold.notum").expect("open fold tab");
                click(cx, p);
            }
            28 => {
                cx.update(|cx| {
                    let root = tabs.read(cx);
                    assert_eq!(cx.windows().len(), 1);
                    assert_eq!(root.documents.len(), 3);
                    assert_eq!(root.current().read(cx).name(), "fold.notum");
                });
                key(cx, "ctrl-tab");
                draw(cx);
                let close = cx.update(|cx| {
                    let root = tabs.read(cx);
                    assert_eq!(root.current().read(cx).name(), "graphics.notum");
                    let tab = root.scroll.bounds_for_item(1).unwrap();
                    point(tab.right() - px(13.), tab.center().y)
                });
                click(cx, close);
                draw(cx);
                cx.update(|cx| {
                    let root = tabs.read(cx);
                    assert_eq!(root.documents.len(), 2);
                    assert_eq!(root.current().read(cx).name(), "graphics.notum");
                });
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-w"
                    } else {
                        "ctrl-w"
                    },
                );
            }
            29 => {
                cx.update(|cx| {
                    let root = tabs.read(cx);
                    assert_eq!(root.current(), &workspace);
                    assert_eq!(root.documents.len(), 1);
                    assert_eq!(editor.read(cx).input_bounds().top(), single_top);
                    assert_eq!(editor.read(cx).selected_range(), 3..10);
                });
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-shift-b"
                    } else {
                        "ctrl-shift-b"
                    },
                );
                assert!(
                    cx.update(|cx| editor
                        .read(cx)
                        .text()
                        .to_string()
                        .starts_with("// **Kitchen** Sync")),
                    "bold shortcut"
                );
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-z"
                    } else {
                        "ctrl-z"
                    },
                );
            }
            30 if cx.update(|cx| {
                let doc = workspace.read(cx);
                doc.mapped_revision == Some(doc.revision)
            }) =>
            {
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-1"
                    } else {
                        "ctrl-1"
                    },
                );
                draw(cx);
                assert!(cx.update(|cx| workspace.read(cx).minimap.is_some()));
            }
            31 => {
                if !cx.update(|cx| {
                    workspace
                        .read(cx)
                        .minimap
                        .as_ref()
                        .unwrap()
                        .read(cx)
                        .first_page_ready()
                }) {
                    continue;
                }
                cx.update(|cx| {
                    let app = workspace.read(cx);
                    let map = app.minimap.as_ref().unwrap().read(cx);
                    let width = map.viewport.size.width;
                    assert!(width >= px(88.) && width <= px(148.));
                    assert!(map.viewport.left() >= editor.read(cx).input_bounds().right());
                    assert_ne!(editor.read(cx).cursor(), at);
                });
                let (location, source_y, offset) = cx.update(|cx| {
                    let map = workspace.read(cx).minimap.as_ref().unwrap().read(cx);
                    let paper = map.paper(map.paper_size().unwrap());
                    (
                        map.viewport.center(),
                        editor.read(cx).scroll_y_f64(),
                        paper.offset(map),
                    )
                });
                wheel(handle, location, -160., cx);
                cx.update(|cx| {
                    let map = workspace.read(cx).minimap.as_ref().unwrap().read(cx);
                    assert!(
                        map.paper(map.paper_size().unwrap()).offset(map) > offset,
                        "scroll minimap"
                    );
                    assert_eq!(
                        editor.read(cx).scroll_y_f64(),
                        source_y,
                        "browse without moving code"
                    );
                    workspace.update(cx, |app, cx| assert!(app.snap_source(at, cx)));
                });
            }
            32 => {
                let Some((point, byte)) = cx.update(|cx| {
                    let map = workspace.read(cx).minimap.as_ref()?.read(cx);
                    let row = map.highlight.as_ref()?;
                    assert!(row.page > 1 && row.span.contains(&at));
                    Some((map.highlight_center()?, row.span.start))
                }) else {
                    continue;
                };
                click(cx, point);
                draw(cx);
                cx.update(|cx| {
                    let app = workspace.read(cx);
                    assert_eq!(app.mode, Mode::Write);
                    let ed = editor.read(cx);
                    assert_eq!(ed.cursor(), byte, "minimap click");
                    assert!(ed.selected_range().is_empty());
                    assert!(
                        ed.input_bounds().contains(
                            &ed.row_bounds(ed.cursor_position().line as usize)
                                .unwrap()
                                .center()
                        )
                    );
                });
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-2"
                    } else {
                        "ctrl-2"
                    },
                );
                draw(cx);
                cx.update(|cx| {
                    assert_eq!(workspace.read(cx).mode, Mode::Split);
                    assert!(workspace.read(cx).minimap.is_none());
                });
                edit(
                    cx,
                    0..EXAMPLE.encode_utf16().count(),
                    "@page(A4)\nOne.\n\n[Go to three](#third)\n@pagebreak(A3)\nTwo.\n@pagebreak(A4)\n# Three {#third}\n@pagebreak\nFour.",
                );
            }
            33 if cx.update(|cx| {
                let app = workspace.read(cx);
                app.pages.len() == 4 && app.mapped_revision == Some(app.revision)
            }) =>
            {
                run(cx, Cmd::Mode(Mode::Read));
                cx.update(|cx| {
                    workspace.read(cx).preview.clone().update(cx, |view, cx| {
                        view.set_format(sheet_formats.next().unwrap(), cx);
                        view.set_zoom(1., cx);
                        view.jump(0, cx);
                    })
                });
            }
            34 => {
                let view = cx.update(|cx| workspace.read(cx).preview.clone());
                if cx.update(|cx| workspace.read(cx).mode == Mode::Read) {
                    let Some((text, link, cursor)) = cx.update(|cx| {
                        let app = workspace.read(cx);
                        let preview = view.read(cx);
                        let row = &app.rows[0];
                        let b = notum_svg::internal_links(&app.pages[0], 0).first()?.bounds;
                        Some((
                            preview.sheet_point(0, row.x + 0.01, row.y + row.height / 2.)?,
                            preview.sheet_point(0, b.x + b.width / 2., b.y + b.height / 2.)?,
                            editor.read(cx).cursor(),
                        ))
                    }) else {
                        continue;
                    };
                    click(cx, text);
                    draw(cx);
                    cx.update(|cx| {
                        assert_eq!(workspace.read(cx).mode, Mode::Read);
                        assert_eq!(view.read(cx).current_page(), 0);
                    });
                    click(cx, link);
                    draw(cx);
                    cx.update(|cx| {
                        assert_eq!(workspace.read(cx).mode, Mode::Read);
                        assert_eq!(view.read(cx).current_page(), 2);
                        assert_eq!(editor.read(cx).cursor(), cursor);
                        view.update(cx, |preview, cx| preview.jump(0, cx));
                    });
                    run(cx, Cmd::Mode(Mode::Split));
                    continue;
                }
                let Some(sheet) = cx.update(|cx| view.read(cx).measured_sheet(sheet_index)) else {
                    continue;
                };
                if sheet_index == 0 {
                    first_sheet = sheet;
                }
                let ratio = if sheet_index == 1 { 297. / 210. } else { 1. };
                assert!((sheet.width / first_sheet.width - ratio).abs() < 0.01);
                assert!((sheet.height / first_sheet.height - ratio).abs() < 0.01);
                if sheet_index < 3 {
                    sheet_index += 1;
                    cx.update(|cx| view.update(cx, |view, cx| view.jump(sheet_index, cx)));
                    continue;
                }
                if let Some(format) = sheet_formats.next() {
                    sheet_index = 0;
                    cx.update(|cx| {
                        view.update(cx, |view, cx| {
                            view.jump(0, cx);
                            view.set_format(format, cx);
                        })
                    });
                    continue;
                }
                run(cx, Cmd::New(ui::MARKDOWN));
            }
            35 => {
                let md = cx.update(|cx| tabs.read(cx).current().clone());
                assert_ne!(md, workspace);
                handle.update(cx, |_, window, cx| {
                    let doc = md.read(cx);
                    assert_eq!(doc.name(), "untitled.md");
                    assert!(doc.error.is_none(), "a blank document is not an error");
                    let editor = doc.editor.clone();
                    editor.update(cx, |state, cx| {
                        state.replace_text_in_range(None, "# Markdown\n\n![Sample](missing.png)\n\n$x \\lt y$\n\n@include(\"literal.notum\")", window, cx);
                    });
                }).unwrap();
            }
            36 if cx.update(|cx| {
                let doc = tabs.read(cx).current().read(cx);
                doc.revision > 0
                    && doc.mapped_revision == Some(doc.revision)
                    && doc.preview.read(cx).first_page_ready()
                    && doc.review.as_ref().is_some_and(|r| r.errors == 0)
            }) =>
            {
                std::fs::write(&reload_path, "# Original").unwrap();
                drop_manuscript(cx);
            }
            37 if cx.update(|cx| {
                let doc = tabs.read(cx).current().read(cx);
                doc.path.as_ref() == Some(&reload_path) && doc.mapped_revision == Some(0)
            }) =>
            {
                let field = cx.update(|cx| tabs.read(cx).current().read(cx).editor.clone());
                cx.update(|cx| field.update(cx, |ed, cx| ed.set_selected_range(2..5, cx)));
                std::fs::write(&reload_path, "# Revised\n@pagebreak\nSecond page").unwrap();
            }
            38 if cx.update(|cx| {
                let doc = tabs.read(cx).current().read(cx);
                doc.pages.len() == 2 && doc.mapped_revision == Some(doc.revision)
            }) =>
            {
                handle
                    .update(cx, |_, window, cx| {
                        let doc = tabs.read(cx).current().read(cx);
                        assert!(!doc.dirty);
                        assert_eq!(doc.saved, "# Revised\n@pagebreak\nSecond page");
                        let field = doc.editor.clone();
                        field.update(cx, |ed, cx| {
                            assert_eq!(ed.text(), "# Revised\n@pagebreak\nSecond page");
                            assert_eq!(ed.selected_range(), 2..5);
                            ed.replace_text_in_range(Some(2..9), "Local", window, cx);
                        });
                    })
                    .unwrap();
                assert!(cx.update(|cx| tabs.read(cx).current().read(cx).dirty));
                std::fs::write(&reload_path, "# External").unwrap();
                let original = cx.update(|cx| tabs.read(cx).current().clone());
                drop_manuscript(cx);
                assert_eq!(cx.update(|cx| tabs.read(cx).current().clone()), original);
                dirty_since = Some(Instant::now());
            }
            39 if dirty_since.unwrap().elapsed() >= Duration::from_millis(1100) => {
                cx.update(|cx| {
                    let doc = tabs.read(cx).current().read(cx);
                    assert!(doc.dirty);
                    assert_eq!(doc.saved, "# Revised\n@pagebreak\nSecond page");
                    assert_eq!(
                        doc.editor.read(cx).text(),
                        "# Local\n@pagebreak\nSecond page"
                    );
                });
                key(
                    cx,
                    if cfg!(target_os = "macos") {
                        "cmd-z"
                    } else {
                        "ctrl-z"
                    },
                );
            }
            40 if cx.update(|cx| {
                let doc = tabs.read(cx).current().read(cx);
                doc.saved == "# External" && doc.mapped_revision == Some(doc.revision)
            }) =>
            {
                cx.update(|cx| {
                    let doc = tabs.read(cx).current().read(cx);
                    assert!(!doc.dirty);
                    assert_eq!(doc.pages.len(), 1);
                    assert_eq!(doc.editor.read(cx).text(), "# External");
                });
                println!(
                    "GPUI smoke passed: clean reload, dirty tab protection, reload after undo, mixed A4/A3/A4/A4 sheets, new Markdown image preview, rendered Write minimap navigation, sidebar shortcut, bold, settings back row, Explorer clicks, three tabs in one window, selection, duplicate open, inactive close, single-tab layout, shortcut conflict, remap, clear, reset, level-fold clicks, comment and undo, palette, settings, scroll link, replace, snippet tab stops, undo, preview modes, quick fix, {status}, folds, error recovery and two-way clicks verified"
                );
                break;
            }
            _ => continue,
        }
        stage += 1;
    }
}

fn wheel(handle: AnyWindowHandle, position: Point<Pixels>, dy: f32, cx: &mut AsyncApp) {
    handle
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position,
                    delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
    handle.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
}

// Use GPUI's real wheel dispatch and layout. These small deltas must move
// the other pane even without crossing a line, let alone a block boundary.
fn check_linked_motion(handle: AnyWindowHandle, workspace: &Entity<Workspace>, cx: &mut AsyncApp) {
    let (source, preview, caret) = cx.update(|cx| {
        let app = workspace.read(cx);
        let ed = app.editor.read(cx);
        (
            ed.input_bounds().center(),
            app.preview.read(cx).viewport.center(),
            ed.selected_range(),
        )
    });
    let measure = |cx: &mut AsyncApp| {
        cx.update(|cx| {
            let app = workspace.read(cx);
            let ed = app.editor.read(cx);
            let view = app.preview.read(cx);
            assert_eq!(ed.selected_range(), caret);
            let paper = view.paper(view.paper_size().unwrap());
            [-ed.scroll_y_f64(), paper.offset(view)]
        })
    };
    for (index, position) in [source, preview].into_iter().enumerate() {
        let initial = measure(cx);
        let mut previous = initial;
        let mut moved = [0u32; 2];
        for i in 0..48 {
            let dy = if i < 24 { -2. } else { 2. };
            wheel(handle, position, dy, cx);
            let next = measure(cx);
            for k in 0..2 {
                let delta = (next[k] - previous[k]) * f64::from(-dy.signum());
                assert!(
                    delta >= -0.02,
                    "reversed at step {i} from {previous:?} to {next:?}"
                );
                if delta > 0.001 {
                    moved[k] += 1;
                }
            }
            previous = next;
        }
        println!(
            "Linked scroll driver {index}, moving frames {moved:?}, start {initial:?}, finish {previous:?}"
        );
        assert!(moved.iter().all(|n| *n >= 46));
        for k in 0..2 {
            assert!((initial[k] - previous[k]).abs() < 1.);
        }
    }
}
