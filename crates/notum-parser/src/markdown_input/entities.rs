//! Decode character references once, leaving malformed references literal.
//! The sorted names come from the HTML named character reference data
//! (<https://html.spec.whatwg.org/entities.json>), semicolon-terminated only.
//! To regenerate the table with Python's standard library, run
//! `python3 crates/notum-parser/tools/entities.py`.
pub(super) fn named(name: &str) -> Option<&'static str> {
    NAMES
        .binary_search_by_key(&name, |&(k, _)| k)
        .ok()
        .map(|i| NAMES[i].1)
}

const NAMES: &[(&str, &str)] = include!("named.in");
