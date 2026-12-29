use notum_schema::{Context::*, ValueType, closest, command, commands, lookup};
use std::collections::{BTreeMap, BTreeSet};

const SPEC: &str = include_str!("../../../docs/language.notum");

fn rows<const N: usize>(style: &str) -> Vec<[&'static str; N]> {
    let mut rows = Vec::new();
    let mut lines = SPEC.lines();
    let marker = format!("@table(style: {style}) {{");
    while lines.any(|line| line == marker) {
        lines.next().expect("table header");
        for line in lines.by_ref().take_while(|line| *line != "}") {
            let mut cells = line.split('|').map(str::trim);
            let mut row = std::array::from_fn(|_| cells.next().expect("missing column"));
            row[0] = row[0].trim_matches('*');
            assert!(cells.next().is_none(), "extra column in {line}");
            rows.push(row);
        }
    }
    assert!(!rows.is_empty(), "missing {style} table");
    rows
}

#[test]
fn grammar_rules_are_unique_and_references_resolve() {
    let mut names = BTreeSet::new();
    for [token, _, _] in rows("tokens") {
        assert!(names.insert(token), "duplicate {token}");
    }
    let rules = rows("grammar");
    for [rule, _] in &rules {
        assert!(names.insert(*rule), "duplicate {rule}");
    }
    for [rule, production] in rules {
        // Only unquoted, non-italic words name other rules.
        let mut closing = Vec::new();
        let mut rest = production;
        while let Some(ch) = rest.chars().next() {
            if matches!(ch, '"' | '*') {
                rest = rest[1..]
                    .split_once(ch)
                    .unwrap_or_else(|| panic!("unclosed {ch} in {rule}"))
                    .1;
            } else if ch.is_ascii_alphabetic() {
                let end = rest
                    .find(|c: char| !c.is_ascii_alphabetic())
                    .unwrap_or(rest.len());
                let word = &rest[..end];
                assert!(
                    word == "or" || names.contains(word),
                    "unknown {word} in {rule}"
                );
                rest = &rest[end..];
            } else {
                match ch {
                    '(' => closing.push(')'),
                    '[' => closing.push(']'),
                    '{' => closing.push('}'),
                    ')' | ']' | '}' => {
                        assert_eq!(closing.pop(), Some(ch), "mismatched group in {rule}")
                    }
                    ' ' => (),
                    _ => panic!("unexpected {ch} in {rule}"),
                }
                rest = &rest[ch.len_utf8()..];
            }
        }
        assert!(closing.is_empty(), "unclosed group in {rule}");
    }
}

#[test]
fn names_defaults_and_snippets_agree_with_the_grammar() {
    let grammar = rows::<2>("grammar")
        .into_iter()
        .map(|[_, production]| production)
        .collect::<Vec<_>>()
        .join("\n")
        .replace(r"\@", "@");
    let mut known = BTreeSet::new();
    for context in [
        Document, Body, Inline, Row, Panel, Grid, Box, Chart, Graph, Group, Draw, Plot, Math, Table,
    ] {
        let mut names = BTreeSet::new();
        for cmd in commands(context) {
            assert!(
                names.insert(cmd.name),
                "duplicate {context:?} @{}",
                cmd.name
            );
            assert_eq!(lookup(context, cmd.name), Some(cmd));
            assert!(!cmd.description.is_empty());
            assert!(cmd.snippet.starts_with(&format!("@{}", cmd.name)));
            assert!(
                grammar.contains(&format!("\"@{}\"", cmd.name)),
                "missing production for @{}",
                cmd.name
            );
            known.insert(cmd.name);
            let mut args = BTreeSet::new();
            let mut position = 0;
            for arg in cmd.arguments {
                assert!(
                    args.insert(arg.name),
                    "duplicate @{} {}",
                    cmd.name,
                    arg.name
                );
                assert!(!arg.description.is_empty());
                if arg.position.is_some() {
                    assert_eq!(cmd.positional(position), Some(arg));
                    position += 1;
                } else {
                    assert_eq!(cmd.option(arg.name), Some(arg));
                }
                if let Some(value) = arg.default {
                    assert!(!arg.required);
                    arg.validate(value).unwrap_or_else(|error| {
                        panic!("@{} {} = {value}: {error}", cmd.name, arg.name)
                    });
                }
            }
        }
    }
    for literal in grammar.split('"').skip(1).step_by(2) {
        if let Some(name) = literal.strip_prefix('@').filter(|s| !s.is_empty()) {
            assert!(known.contains(name), "missing @{name} in catalog");
        }
    }
}

#[test]
fn command_signatures_depend_on_scope() {
    assert!(command("box").is_some());
    assert!(lookup(Document, "box").is_none());
    assert!(lookup(Row, "box").unwrap().option("caption").is_none());
    assert!(lookup(Panel, "box").unwrap().option("caption").is_some());
    assert!(lookup(Box, "columns").is_none());
    assert!(lookup(Group, "group").is_some());
    assert!(lookup(Group, "edge").is_none());
    assert_eq!(
        lookup(Chart, "line").unwrap().positional(0).unwrap().kind,
        ValueType::DatasetColumn
    );
    assert_eq!(
        lookup(Draw, "line").unwrap().positional(0).unwrap().kind,
        ValueType::Point
    );
    assert!(lookup(Draw, "polygon").unwrap().positional(10).is_some());
    assert!(lookup(Draw, "line").unwrap().positional(2).is_none());
    let data = command("data").unwrap();
    assert!(data.option("id").unwrap().required);
    assert!(data.positional(0).is_none());
    assert!(data.snippet.starts_with("@data(id: "));
}

#[test]
fn test_lookup_matches_enumeration_across_contexts() {
    // -- Setup & Fixtures
    let contexts = [
        Document, Body, Inline, Row, Panel, Grid, Box, Chart, Graph, Group, Draw, Plot, Math, Table,
    ];
    let mut names = contexts
        .into_iter()
        .flat_map(commands)
        .map(|spec| spec.name)
        .collect::<BTreeSet<_>>();
    names.extend(["", "@page", "Page", "paGe", "section1", "Écart", "unknown"]);

    // -- Exec & Check
    for context in contexts {
        for &name in &names {
            let expected = commands(context).find(|spec| spec.name == name);
            assert_eq!(lookup(context, name), expected, "{context:?} @{name}");
        }
    }
}

#[test]
fn paper_choices_and_dimensions_match_the_specification() {
    let paper = command("page").unwrap().option("paper").unwrap();
    let mut documented = BTreeSet::from(["custom".to_owned()]);
    let mut check = |name: String, dimensions: &str| {
        let size = notum_schema::paper_size(&name).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(
            format!("{} × {}", size.width_mm, size.height_mm),
            dimensions,
            "{name}"
        );
        assert!(documented.insert(name));
    };
    for [number, a, b, c, jis] in rows("paperSizes") {
        for (prefix, dimensions) in [("A", a), ("B", b), ("C", c), ("JIS-B", jis)] {
            check(format!("{prefix}{number}"), dimensions);
        }
    }
    for [name, dimensions, _] in rows("otherSizes") {
        check(name.to_owned(), dimensions);
    }
    assert_eq!(documented.len(), paper.choices().len());
    for &choice in paper.choices() {
        assert!(
            documented.remove(choice),
            "unexpected or duplicate {choice}"
        );
    }
}

#[test]
fn simple_values_keep_source_spelling_and_bounds() {
    for (name, option, valid, invalid) in [
        ("page", "width", "25mm", "24mm"),
        ("page", "language", r#""zh-Hant""#, r#""en-""#),
        ("page", "margin", "0mm", "NaNmm"),
        ("section", "id", r#""sec:abc""#, r#""math-1""#),
        ("paragraph", "size", "64pt", "65pt"),
        ("graph", "spacing", "10mm", "200mm"),
        ("graph", "layout", "layout-rs", "unknown"),
        ("chart", "width", "100%", "0%"),
        ("plot", "range", "-pi..=pi", "pi"),
        ("graph", "columns", "1", "129"),
    ] {
        let arg = command(name).unwrap().option(option).unwrap();
        assert!(
            arg.validate(valid).is_ok(),
            "{name}.{option} should accept {valid}"
        );
        assert!(arg.validate(invalid).unwrap_err().contains("expected"));
    }
}

#[test]
fn typo_suggestions_are_deterministic_and_bounded() {
    assert_eq!(
        closest("paeg", commands(Document).map(|c| c.name)),
        Some("page")
    );
    for choices in [["rows", "row"], ["row", "rows"]] {
        assert_eq!(closest("rowx", choices.into_iter()), Some("row"));
    }
    for word in ["", "🪴", "unrelated", &"a".repeat(2048)] {
        assert_eq!(closest(word, ["page"].into_iter()), None);
    }
}

#[test]
fn coordinates_allow_bare_points_but_pen_widths_require_absolute_lengths() {
    let point = lookup(Draw, "line").unwrap().positional(0).unwrap();
    for raw in ["(10, 20)", "(12pt,-9mm)", "P_2", "Q-1.collector"] {
        assert!(point.validate(raw).is_ok());
    }
    for raw in ["(10)", "(NaN, 3)", "(0, 10000mm)", "Q.", ".a", "Q.a.b"] {
        assert!(point.validate(raw).is_err());
    }
    for (context, name, key) in [
        (Draw, "line", "stroke"),
        (Draw, "mesh", "stroke"),
        (Document, "graph", "node_stroke"),
        (Document, "graph", "edge_stroke"),
        (Graph, "node", "stroke"),
        (Plot, "function", "thickness"),
        (Plot, "guide", "thickness"),
    ] {
        let field = lookup(context, name).unwrap().option(key).unwrap();
        for raw in ["1.35pt", "4px", "0.2mm", "0.1cm", "0.1in"] {
            field.validate(raw).unwrap();
        }
        for raw in ["1", "pi/2", "0pt", "-2px", "1em", "10%", "1in"] {
            assert!(field.validate(raw).is_err(), "{name}.{key}: {raw}");
        }
        let (min, max, above) = if key == "thickness" {
            ("0.1pt", "10pt", "10.1pt")
        } else {
            ("0.01pt", "64pt", "64.1pt")
        };
        field.validate(min).unwrap();
        field.validate(max).unwrap();
        assert!(field.validate(above).is_err());
    }
}

// Interpret just the specification's signature notation. Compare positions in
// order, but ignore the editorial order of named fields.
fn field(arg: &notum_schema::ArgumentSpec) -> String {
    use ValueType::*;
    let kind = match arg.kind {
        Enum(["true", "false", "on", "off"]) => "Switch".into(),
        // The paper tables above check every member of this named domain.
        Enum(_) if arg.name == "paper" => "PaperSize".into(),
        Enum(items) => items.join("|"),
        Integer(a, b) => format!("Integer[{a}..{b}]"),
        Points(a, b) => format!("pt[{a}..{b}]"),
        Millimetres(a, u16::MAX) => format!("mm[{a}..]"),
        Millimetres(a, b) => format!("mm[{a}..{b}]"),
        Length(a, b) => format!("Length[{a}..{b}]"),
        other => format!("{other:?}"),
    };
    format!(
        "{}{}{}{}:{kind}{}",
        if arg.position.is_some() { "+" } else { "" },
        arg.name,
        if arg.variadic { "..." } else { "" },
        if arg.required { "!" } else { "" },
        arg.default
            .map_or_else(std::string::String::new, |d| format!("={d}"))
    )
}

fn normalise(args: Vec<String>) -> Vec<String> {
    let (mut positions, mut names): (Vec<_>, Vec<_>) =
        args.into_iter().partition(|arg| arg.starts_with('+'));
    names.sort();
    positions.extend(names);
    positions
}

#[test]
fn every_signature_matches_the_specification() {
    let mut groups = BTreeMap::<String, Vec<String>>::new();
    let mut signatures = BTreeMap::new();
    for [names, positional, named] in rows("signatures") {
        let mut args = Vec::new();
        for (prefix, fields) in [("+", positional), ("", named)] {
            for part in fields.split(", ").filter(|s| *s != "—") {
                if part.contains(':') {
                    let spec = part.replace(' ', "").replace('/', "|").replace(r"\*", "*");
                    args.push(format!("{prefix}{spec}"));
                } else {
                    let group = groups
                        .get(part)
                        .unwrap_or_else(|| panic!("unknown field group {part}"));
                    assert!(
                        group
                            .iter()
                            .all(|arg| arg.starts_with('+') == (prefix == "+")),
                        "wrong column for {part} in {names}"
                    );
                    args.extend_from_slice(group);
                }
            }
        }
        for name in names.split(", ") {
            let target = if name.starts_with('@') {
                &mut signatures
            } else {
                &mut groups
            };
            assert!(
                target.insert(name.to_owned(), args.clone()).is_none(),
                "duplicate {name}"
            );
        }
    }
    let mut expected = BTreeMap::new();
    for context in [
        Document, Body, Inline, Row, Panel, Grid, Box, Chart, Graph, Group, Draw, Plot, Math, Table,
    ] {
        for cmd in commands(context).filter(|cmd| !cmd.arguments.is_empty()) {
            // Contexts that inherit a command use the same signature. A local
            // overload (e.g. chart.line vs draw.line) needs its own entry.
            let key = if lookup(Document, cmd.name) == Some(cmd) {
                format!("@{}", cmd.name)
            } else {
                let owner = if context == Group { Graph } else { context };
                format!(
                    "@{}.{}",
                    format!("{owner:?}").to_ascii_lowercase(),
                    cmd.name
                )
            };
            expected.insert(key, cmd);
        }
    }
    for (name, cmd) in expected {
        let args = signatures
            .remove(&name)
            .unwrap_or_else(|| panic!("missing signature for {name}"));
        assert_eq!(
            normalise(args),
            normalise(cmd.arguments.iter().map(field).collect()),
            "{name}"
        );
    }
    assert!(signatures.is_empty(), "unknown signatures {signatures:?}");
}
