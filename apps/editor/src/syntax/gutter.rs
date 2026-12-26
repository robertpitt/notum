use super::*;
use gpui_kit::{
    AssetSource,
    base::input::{LineDecoration, LineDecorationProvider},
    rgb,
};
use std::borrow::Cow;

#[cfg(not(target_family = "wasm"))]
use gpui_kit::assets::AllAssets as Icons;
// The default web source loads icons from a CDN. Keep the editor self-contained.
#[cfg(target_family = "wasm")]
gpui_kit::assets::icon_assets!(
    Icons,
    [
        BookOpen,
        ChevronDown,
        ChevronLeft,
        ChevronRight,
        ChevronUp,
        Close,
        X,
        Cpu,
        Eye,
        FileText,
        FolderOpen,
        Keyboard,
        Link,
        Maximize,
        Menu,
        Minus,
        PanelLeft,
        PanelLeftClose,
        PanelLeftOpen,
        Plus,
        Settings,
        Check,
        Search,
        Replace,
        ArrowUp,
        ArrowDown,
        CircleX,
        Ellipsis,
        ExternalLink
    ]
);

const DOT: &str = "icons/notum-color.svg";
pub struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if path == DOT {
            return Ok(Some(Cow::Borrowed(br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><circle cx="8" cy="8" r="4.5"/></svg>"#)));
        }
        Icons.load(path)
    }
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Icons.list(path)
    }
}

pub(super) struct Dots(pub Rc<RefCell<Syntax>>);
impl LineDecorationProvider for Dots {
    fn has_gutter_icons(&self) -> bool {
        true
    }
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        let syntax = self.0.borrow();
        let dots = &syntax.dots;
        dots[dots.partition_point(|(row, _)| *row < rows.start)..]
            .iter()
            .take_while(|(row, _)| *row < rows.end)
            .map(|&(row, color)| LineDecoration::new(row).with_gutter_icon(DOT, rgb(color).into()))
            .collect()
    }
}
pub(super) fn collect(source: &str) -> Vec<(usize, u32)> {
    source
        .lines()
        .enumerate()
        .filter_map(|(row, line)| {
            line.match_indices('#').find_map(|(at, _)| {
                let hex = line.get(at + 1..at + 7)?;
                if !hex.bytes().all(|b| b.is_ascii_hexdigit())
                    || line
                        .as_bytes()
                        .get(at + 7)
                        .is_some_and(u8::is_ascii_hexdigit)
                {
                    return None;
                }
                Some((row, u32::from_str_radix(hex, 16).ok()?))
            })
        })
        .collect()
}
