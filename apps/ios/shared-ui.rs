//! Emit the same 24-point paths and light palette as the Android GPUI host.
//! This host tool needs neither GPUI nor an iOS Rust runtime.
#![allow(dead_code)]
#[path = "../../crates/notem-ui/src/color.rs"]
mod color;
#[path = "../../crates/notem-ui/src/icon_paths.rs"]
mod paths;

fn main() {
    use paths::Icon::*;
    println!("import SwiftUI\n\nenum Glyph {{");
    for icon in [
        Open, Add, Documents, Export, Save, More, Previous, Next, Smaller, Larger, Fit, Undo, Redo,
        Find, Tools, Outline, Insert, Close,
    ] {
        println!(
            "    static let {}: [[(CGFloat, CGFloat)]] = {:?}",
            format!("{icon:?}").to_lowercase(),
            icon.strokes()
        );
    }
    println!("}}\n\nenum Palette {{");
    for (name, rgb) in [
        ("ink", color::INK),
        ("subtle", color::SUBTLE),
        ("accent", color::ACCENT),
        ("rule", color::RULE),
        ("panel", color::PANEL),
        ("track", color::TRACK),
        ("chrome", color::CHROME),
        ("selected", color::SELECTED),
        ("canvas", color::CANVAS),
    ] {
        println!(
            "    static let {name} = Color(red: {} / 255.0, green: {} / 255.0, blue: {} / 255.0)",
            rgb >> 16,
            (rgb >> 8) & 255,
            rgb & 255
        );
    }
    println!("}}");
}
