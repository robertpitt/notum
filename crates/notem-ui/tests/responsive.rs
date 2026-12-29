use notem_ui::{
    Density, InputMethod, Insets, LayoutOptions, LayoutRect, Mode, NavigationLayout, PaneLayout,
    PanelPresentation, ToolbarAction, UiEnvironment, WorkspaceLayout,
};

fn layout(env: &UiEnvironment, mode: Mode) -> WorkspaceLayout {
    WorkspaceLayout::resolve(env, &LayoutOptions::default(), mode)
}

#[test]
fn split_workspace_adapts_from_small_phones_to_desktops() {
    use InputMethod::{Hybrid, Pointer, Touch};
    use NavigationLayout::{Drawer, Sidebar};
    use PaneLayout::{SideBySide, Stacked};
    use PanelPresentation::{Dialog, Sheet};

    for (width, height, input, panes, navigation, panels) in [
        (320., 568., Touch, Stacked, Drawer, Sheet),
        (390., 844., Touch, Stacked, Drawer, Sheet),
        (844., 390., Touch, SideBySide, Drawer, Dialog),
        (600., 960., Touch, SideBySide, Drawer, Dialog),
        (768., 1024., Hybrid, SideBySide, Drawer, Dialog),
        (1024., 768., Hybrid, SideBySide, Sidebar, Dialog),
        (1280., 800., Pointer, SideBySide, Sidebar, Dialog),
        (1920., 1080., Pointer, SideBySide, Sidebar, Dialog),
    ] {
        let env = UiEnvironment::new(width, height, input);
        let plan = layout(&env, Mode::Split);
        assert_eq!(
            (plan.panes, plan.navigation, plan.panels),
            (panes, navigation, panels),
            "{width} × {height}"
        );
        assert!(plan.toolbar.shows(ToolbarAction::More));
        assert!(plan.minimap.is_none());
        let source = plan.source.unwrap();
        let preview = plan.preview.unwrap();
        assert_eq!((source.x, source.y), (0., 0.));
        assert_eq!(
            (preview.x + preview.width, preview.y + preview.height),
            (width, height)
        );
        if panes == Stacked {
            assert_eq!((source.width, preview.width), (width, width));
            assert_eq!(source.height, preview.y);
        } else {
            assert_eq!((source.height, preview.height), (height, height));
            assert_eq!(source.width, preview.x);
        }
    }
}

#[test]
fn input_changes_targets_independently_of_viewport_size() {
    for (input, density) in [
        (InputMethod::Pointer, Density::Compact),
        (InputMethod::Keyboard, Density::Compact),
        (InputMethod::Touch, Density::Touch),
        (InputMethod::Hybrid, Density::Touch),
    ] {
        for width in [420., 1280.] {
            let env = UiEnvironment::new(width, 800., input);
            let plan = layout(&env, Mode::Split);
            assert_eq!(plan.density, density, "{input:?} at {width}");
            // The narrow header must make room for touch targets.
            assert_eq!(
                plan.toolbar.overflows(ToolbarAction::Export),
                width == 420. && density == Density::Touch,
                "{input:?} at {width}"
            );
        }
    }
}

#[test]
fn safe_area_and_chrome_reduce_pane_space_without_double_counting_the_keyboard() {
    let mut env = UiEnvironment::new(640., 960., InputMethod::Touch);
    env.safe_area = Insets {
        left: 12.,
        right: 12.,
        top: 24.,
        bottom: 30.,
    };
    env.chrome = Insets {
        left: 24.,
        right: 0.,
        top: 54.,
        bottom: 48.,
    };
    let initial = layout(&env, Mode::Split);
    assert_eq!(initial.panes, PaneLayout::Stacked);
    let source = initial.source.unwrap();
    assert_eq!((source.x, source.y, source.width), (36., 78., 592.));
    let preview = initial.preview.unwrap();
    assert_eq!(preview.y + preview.height, 882.);

    env.keyboard_height = 300.;
    let preview = layout(&env, Mode::Split).preview.unwrap();
    assert_eq!(preview.y + preview.height, 612.);
    env.keyboard_height = 0.;
    assert_eq!(layout(&env, Mode::Split), initial);
}

#[test]
fn resizing_and_larger_text_preserve_the_requested_mode() {
    let mut env = UiEnvironment::new(768., 1024., InputMethod::Hybrid);
    let original = layout(&env, Mode::Split);
    env.text_scale = 1.5;
    let large = layout(&env, Mode::Split);
    assert_eq!(large.panes, PaneLayout::Stacked);
    assert_eq!(large.panels, PanelPresentation::Sheet);
    assert!(large.source.is_some() && large.preview.is_some());

    env.text_scale = 1.;
    env.width = 390.;
    let write = layout(&env, Mode::Write);
    assert_eq!(write.panes, PaneLayout::Single);
    assert!(write.source.is_some() && write.preview.is_none() && write.minimap.is_none());
    env.width = 768.;
    assert!(layout(&env, Mode::Write).minimap.is_some());
    let read = layout(&env, Mode::Read);
    assert_eq!(read.panes, PaneLayout::Single);
    assert!(read.source.is_none() && read.preview.is_some() && read.minimap.is_none());
    assert_eq!(layout(&env, Mode::Split), original);
}

#[test]
fn foldable_uses_the_physical_divider_instead_of_the_midpoint() {
    let mut env = UiEnvironment::new(900., 720., InputMethod::Touch);
    env.hinge = Some(LayoutRect {
        x: 400.,
        y: 0.,
        width: 25.,
        height: 720.,
    });
    let plan = layout(&env, Mode::Split);
    assert_eq!(plan.panes, PaneLayout::SideBySide);
    assert_eq!(plan.source.unwrap().width, 400.);
    let preview = plan.preview.unwrap();
    assert_eq!((preview.x, preview.width), (425., 475.));
}

#[test]
fn sidebar_yields_to_the_document_and_returns_without_losing_the_ratio() {
    let mut env = UiEnvironment::new(1024., 800., InputMethod::Pointer);
    let options = LayoutOptions {
        sidebar_width: 224.,
        split_ratio: 0.625,
        minimap: false,
    };
    let resolve = |env: &UiEnvironment| WorkspaceLayout::resolve(env, &options, Mode::Split);
    let wide = resolve(&env);
    assert_eq!(wide.sidebar.unwrap().width, 224.);
    let source = wide.source.unwrap();
    assert_eq!((source.x, source.width), (224., 500.));
    assert_eq!(wide.preview.unwrap().x, 724.);
    assert!(
        WorkspaceLayout::resolve(&env, &options, Mode::Write)
            .minimap
            .is_none()
    );
    env.width = 1023.5;
    let narrow = resolve(&env);
    assert_eq!(narrow.navigation, NavigationLayout::Drawer);
    assert!(narrow.sidebar.is_none());
    assert_eq!(narrow.source.unwrap().x, 0.);
    env.width = 1024.;
    assert_eq!(resolve(&env), wide);
    let oversized = LayoutOptions {
        sidebar_width: 425.,
        ..options
    };
    let plan = WorkspaceLayout::resolve(&env, &oversized, Mode::Split);
    assert_eq!(plan.navigation, NavigationLayout::Drawer);
    assert_eq!(plan.preview.unwrap().width, 384.);
}

#[test]
fn split_preserves_minimum_sizes_when_space_allows() {
    let mut env = UiEnvironment::new(600., 400., InputMethod::Touch);
    let resolve = |env: &UiEnvironment, split_ratio| {
        WorkspaceLayout::resolve(
            env,
            &LayoutOptions {
                split_ratio,
                ..Default::default()
            },
            Mode::Split,
        )
    };
    assert_eq!(resolve(&env, -1.).source.unwrap().width, 240.);
    assert_eq!(resolve(&env, 1.).preview.unwrap().width, 240.);
    assert_eq!(resolve(&env, f32::NAN), layout(&env, Mode::Split));
    env.width = 599.5;
    assert_eq!(resolve(&env, 0.).source.unwrap().height, 96.);
    env.keyboard_height = 209.;
    assert_eq!(resolve(&env, 0.).source.unwrap().width, 240.);
    env.width = 390.;
    assert_eq!(resolve(&env, 0.).source.unwrap().height, 95.5);
}

#[test]
fn horizontal_fold_and_edge_obstructions_exclude_unusable_space() {
    let mut env = UiEnvironment::new(900., 720., InputMethod::Touch);
    env.chrome.top = 86.;
    env.chrome.bottom = 54.;
    let fold = LayoutRect {
        x: 0.,
        y: 330.,
        width: 900.,
        height: 22.,
    };
    env.hinge = Some(fold);
    let split = layout(&env, Mode::Split);
    assert_eq!(split.panes, PaneLayout::Stacked);
    assert_eq!(split.source.unwrap().height, 244.);
    assert_eq!(split.preview.unwrap().y, 352.);
    assert_eq!(split.preview.unwrap().height, 314.);
    assert_eq!(layout(&env, Mode::Read).preview, split.preview);
    // A keyboard or chrome change can leave a sliver above the hinge.
    env.chrome.top = 329.;
    let split = layout(&env, Mode::Split);
    assert_eq!(split.panes, PaneLayout::SideBySide);
    assert_eq!(split.source.unwrap().y, 352.);
    env.hinge = Some(LayoutRect {
        y: 330.,
        height: 0.,
        ..fold
    });
    env.chrome.top = 86.;
    assert_eq!(layout(&env, Mode::Split).preview.unwrap().y, 330.);
}

#[test]
fn invalid_and_fully_obscured_windows_have_bounded_geometry() {
    let mut env = UiEnvironment::new(f32::INFINITY, -100., InputMethod::Hybrid);
    env.text_scale = f32::NAN;
    env.safe_area.left = -30.;
    env.keyboard_height = f32::NAN;
    for mode in Mode::ALL {
        let plan = layout(&env, mode);
        assert!(plan.toolbar.needs_scroll());
        for pane in plan.source.into_iter().chain(plan.preview) {
            assert_eq!(pane, LayoutRect::default());
        }
    }
    env.width = 320.;
    env.height = 480.;
    env.keyboard_height = 500.;
    env.chrome.top = 54.;
    let plan = layout(&env, Mode::Split);
    assert_eq!(plan.preview.unwrap().height, 0.);
    assert_eq!(plan.source.unwrap().height, 0.);
}

#[test]
fn toolbar_uses_the_contiguous_header_and_measured_switch() {
    let mut env = UiEnvironment::new(900., 720., InputMethod::Touch);
    env.hinge = Some(LayoutRect {
        x: 400.,
        y: 0.,
        width: 25.,
        height: 720.,
    });
    env.safe_area.right = 3.;
    env.modes_width = Some(210.);
    env.toolbar_reserved = 10.;
    let plan = layout(&env, Mode::Split);
    let region = plan.toolbar_region;
    assert_eq!((region.x, region.width), (425., 472.));
    assert_eq!(plan.panel_region, plan.preview.unwrap());
    assert!(plan.toolbar.shows(ToolbarAction::Help));
    assert!(plan.toolbar.shows(ToolbarAction::Documents));
    assert!(plan.toolbar.overflows(ToolbarAction::Export));
    env.toolbar_reserved += 0.5;
    assert!(
        layout(&env, Mode::Split)
            .toolbar
            .overflows(ToolbarAction::Documents)
    );
}

#[test]
fn document_surfaces_stay_disjoint_through_fractional_resizes() {
    let mut env = UiEnvironment::new(0., 480., InputMethod::Hybrid);
    env.chrome.top = 54.;
    env.keyboard_height = 280.;
    env.safe_area.left = 8.;
    let options = LayoutOptions {
        sidebar_width: 280.,
        split_ratio: 0.65,
        ..Default::default()
    };
    for width in [0., 8., 40., 327.5, 488., 608., 768., 1032., 1440.5] {
        env.width = width;
        for mode in Mode::ALL {
            let plan = WorkspaceLayout::resolve(&env, &options, mode);
            let mut previous: Option<LayoutRect> = None;
            for rect in [plan.sidebar, plan.source, plan.preview, plan.minimap]
                .into_iter()
                .flatten()
            {
                assert!(rect.width >= 0. && rect.height >= 0.);
                assert!(rect.x >= width.min(8.) && rect.x + rect.width <= width);
                assert!(rect.y >= 54. && rect.y + rect.height <= 200.);
                if let Some(before) = previous {
                    assert!(
                        before.x + before.width <= rect.x || before.y + before.height <= rect.y
                    );
                }
                previous = Some(rect);
            }
        }
    }
}

#[test]
fn touch_bars_leave_room_for_native_content_and_share_action_priorities() {
    let mut env = UiEnvironment::new(390., 844., InputMethod::Touch);
    let density = env.input.density();
    env.chrome.top = density.bar_height() + density.status_height();
    env.chrome.bottom = density.bar_height();
    let phone = layout(&env, Mode::Split);
    assert_eq!(phone.source.unwrap().y, 86.);
    assert_eq!(phone.preview.unwrap().height, 352.);
    assert_eq!(phone.minimum_pane_extent(), 96.);
    assert!(phone.footer.editing && phone.footer.formatting);
    assert!(!phone.footer.reading && !phone.footer.tools);
    assert_eq!(phone.header_padding, 6.);
    let read = layout(&env, Mode::Read);
    assert_eq!(read.minimum_pane_extent(), 0.);
    assert!(read.footer.reading && read.footer.page_count);
    assert!(!read.footer.editing && !read.footer.fit);
    env.width = 770.;
    let tablet = layout(&env, Mode::Split);
    assert!(tablet.footer.editing && tablet.footer.tools);
    assert!(tablet.footer.reading && tablet.footer.fit);
    assert_eq!(tablet.minimum_pane_extent(), 240.);
    env.text_scale = 1.5;
    let enlarged = layout(&env, Mode::Split);
    assert!(!enlarged.footer.reading);
    assert_eq!(enlarged.minimum_pane_extent(), 144.);
    env.text_scale = 1.;
    env.paginated = false;
    assert!(!layout(&env, Mode::Split).footer.reading);
    assert!(layout(&env, Mode::Write).minimap.is_none());
}
