use notum_schema::{Context, command, lookup};

#[test]
fn plot_intervals_require_two_inclusive_bounds() {
    let domain = command("plot").unwrap().option("domain").unwrap();
    for raw in ["-pi..=pi", "0.5 ..= 2.75", "0..=2*pi"] {
        domain.validate(raw).unwrap();
    }
    for raw in ["0..1", "0..=", "..=1", "1..=2..=3", "1..==2", "1..2..=3"] {
        assert!(domain.validate(raw).is_err(), "{raw}");
    }
}

#[test]
fn named_aliases_and_inferred_bodies() {
    for (cmd, key) in [
        ("page", "paper"),
        ("columns", "count"),
        ("figure", "source"),
        ("list", "type"),
    ] {
        let spec = command(cmd).unwrap();
        assert_eq!(spec.option(key), spec.positional(0));
    }
    assert!(lookup(Context::Inline, "footnote").is_some());
    for name in ["figure", "chart"] {
        assert!(!command(name).unwrap().requires_body());
    }
    let id = command("section").unwrap().option("id").unwrap();
    for raw in ["sec:1", "\"sec:1\""] {
        id.validate(raw).unwrap();
    }
    for raw in ["math-1", "bib-abc", "\"f1-x\"", "🍎"] {
        assert!(id.validate(raw).is_err());
    }
}

#[test]
fn native_and_structured_values() {
    for (cmd, key, raw, native) in [
        (
            "page",
            "features",
            "{liga: false, kern: true, cv01: 7}",
            "{liga:0,kern:1,cv01:7}",
        ),
        ("table", "widths", "[40%,auto,24mm]", "[40%,auto,24mm]"),
        ("columns", "widths", "[25%,1fr,2fr]", "[25%,25%,50%]"),
        ("grid", "regions", "[[top,top], [a,b]]", "[[top,top],[a,b]]"),
        ("table", "align", "[left, decimal]", "[left,decimal]"),
        ("chart", "grid", "true", "on"),
        ("table", "widths", "[20mm,1fr,2fr]", "[20mm,1fr,2fr]"),
        ("box", "width", "2fr", "2fr"),
        ("paragraph", "keep_next", "false", "off"),
    ] {
        let field = command(cmd).unwrap().option(key).unwrap();
        field.validate(raw).unwrap();
        assert_eq!(field.canonical(raw).unwrap(), native);
        assert_eq!(field.canonical(native).unwrap(), native);
    }
    for (cmd, key, raw) in [
        ("page", "features", r#""liga=1,kern=1""#),
        ("grid", "regions", r#""top top / a b""#),
        ("columns", "widths", r#""50%,50%""#),
        ("table", "widths", r#""50%,auto""#),
        ("table", "align", r#""left,decimal""#),
        ("page", "features", "{liga: true, liga: false}"),
        ("page", "features", "{extra: true}"),
        ("grid", "regions", "[[a, b], [@include]]"),
        ("columns", "widths", "[NaNfr, 1fr]"),
        ("box", "width", "0fr"),
        ("columns", "widths", "[-1fr, 1fr]"),
        ("table", "align", "[left, ]"),
        ("table", "align", "[left, centre]"),
    ] {
        assert!(
            command(cmd)
                .unwrap()
                .option(key)
                .unwrap()
                .validate(raw)
                .is_err(),
            "{raw}"
        );
    }
}
