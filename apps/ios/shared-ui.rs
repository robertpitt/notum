//! Emit the shared controls, 24-point paths and light palette for SwiftUI.
//! This host tool needs neither GPUI nor an iOS Rust runtime.
#![allow(dead_code)]
#[path = "../../crates/notem-ui/src/color.rs"]
mod color;
#[allow(unused_imports)]
#[path = "../../crates/notem-ui/src/layout/mod.rs"]
mod layout;
#[path = "../../crates/notem-ui/src/icon_paths.rs"]
mod paths;

fn main() {
    use paths::Icon::*;
    println!("import SwiftUI\n\nenum TouchMetrics {{");
    for (name, value) in [
        ("target", layout::Density::Touch.height()),
        ("dockInset", layout::DOCK_INSET),
        ("dockClearance", layout::DOCK_CLEARANCE),
        ("spacing", layout::SEGMENT_SPACING),
        ("segmentPadding", layout::TOUCH_SEGMENT_PADDING),
    ] {
        println!("    static let {name}: CGFloat = {value}");
    }
    println!("}}\n\nenum Mode: UInt8, CaseIterable {{");
    for mode in layout::Mode::ALL {
        println!("    case {}", format!("{mode:?}").to_lowercase());
    }
    println!("    var label: String {{ switch self {{");
    for mode in layout::Mode::ALL {
        println!(
            "        case .{}: {:?}",
            format!("{mode:?}").to_lowercase(),
            mode.label()
        );
    }
    println!("    }} }}\n}}\n\nenum Glyph {{");
    for icon in [
        Open, Add, Documents, Export, Save, More, Previous, Next, Smaller, Larger, Fit, Undo, Redo,
        Find, Tools, Outline, Insert, Close, Help,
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
