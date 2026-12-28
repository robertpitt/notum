//! Notum's default symbol vocabulary. These names are never reserved, and the
//! literal importer uses an empty environment instead of these conventions.
use super::{Command, Scope};
use std::sync::LazyLock;

pub(super) static SYMBOLS: LazyLock<Scope> = LazyLock::new(|| {
    let mut map = Scope::new();
    let mut add = |key: String, style: &str, letter: char| {
        if !notum_math_syntax::is_builtin(&key) {
            map.insert(
                key,
                Command {
                    args: 0,
                    default: None,
                    body: format!("\\{style}{{{letter}}}"),
                },
            );
        }
    };
    for ch in "CENPQRZ".chars() {
        add(ch.to_string(), "mathbb", ch);
    }
    for ch in 'A'..='Z' {
        for (prefix, style) in [
            ("c", "mathcal"),
            ("cal", "mathcal"),
            ("bb", "mathbb"),
            ("mb", "mathbb"),
            ("bf", "mathbf"),
            ("b", "mathbf"),
            ("frak", "mathfrak"),
        ] {
            add(format!("{prefix}{ch}"), style, ch);
        }
    }
    for ch in 'a'..='z' {
        add(format!("bf{ch}"), "mathbf", ch);
        // b + letter is reserved for the conventional vector coordinates.
        if "uvwxyz".contains(ch) {
            add(format!("b{ch}"), "bm", ch);
        }
    }
    for (name, body) in [
        ("real", r"\mathbb{R}"),
        ("Real", r"\mathbb{R}"),
        ("Reals", r"\mathbb{R}"),
        ("Naturals", r"\mathbb{N}"),
        ("Integers", r"\mathbb{Z}"),
        ("Complex", r"\mathbb{C}"),
        ("Prob", r"\mathbb{P}"),
        ("IE", r"\mathbb{E}"),
        ("wt", r"\widetilde"),
        ("wh", r"\widehat"),
        ("ra", r"\rightarrow"),
        ("la", r"\leftarrow"),
        ("lra", r"\leftrightarrow"),
        ("Ra", r"\Rightarrow"),
        ("La", r"\Leftarrow"),
        ("Lra", r"\Leftrightarrow"),
        ("iso", r"\cong"),
    ] {
        if !notum_math_syntax::is_builtin(name) {
            map.insert(
                name.to_owned(),
                Command {
                    args: 0,
                    default: None,
                    body: body.to_owned(),
                },
            );
        }
    }
    map
});
