use notum_schema::{Context, PALETTE, command, lookup, theme_role, visual_field};

#[test]
fn theme_names_and_roles_share_target_schemas() {
    let theme = command("theme").unwrap();
    assert!(!theme.requires_body());
    assert_eq!(
        theme.positional(0).unwrap().choices(),
        ["article", "report", "book", "letter", "slides"]
    );
    assert!(theme.positional(0).unwrap().validate("latex").is_err());
    assert_eq!(theme_role("byline"), command("author"));
    for key in ["size", "leading", "color", "face", "space_after"] {
        assert!(visual_field(key).is_some());
        for role in [
            "title",
            "chapter",
            "appendix",
            "author",
            "abstract",
            "section",
            "subsection",
            "subsubsection",
            "paragraph",
        ] {
            assert!(
                theme_role(role).unwrap().option(key).is_some(),
                "{role}.{key}"
            );
        }
    }
    for key in ["id", "caption", "note", "source", "label", "data", "alt"] {
        assert!(visual_field(key).is_none());
    }
    for (role, key, good, bad) in [
        ("paragraph", "leading", "72pt", "73pt"),
        ("title", "size", "64pt", "65pt"),
        ("section", "color", "light-black", "none"),
        ("draw.line", "opacity", "0.5", "1.2"),
        ("draw.line", "stroke", "0.2mm", "-1pt"),
        ("plot.function", "dash", "dashed", "dotted"),
        ("graph.node", "shape", "rounded", "triangle"),
        ("graph.node", "fill", "\"#ff0aaa\"", "\"#aaa\""),
        ("graph.edge", "color", "black", "banana"),
        ("graph.edge", "stroke", "1pt", "0pt"),
        ("table.header", "fill", "white", "none"),
        ("table.cell", "padding", "2pt", "-1mm"),
        ("draw", "style", "[outline, tinted]", "[foo, ]"),
        ("table", "style", "base", "[a,b,@page]"),
    ] {
        let field = theme_role(role).unwrap().option(key).unwrap();
        assert!(field.validate(good).is_ok(), "{role}.{key}");
        assert!(field.validate(bad).is_err(), "{role}.{key}");
    }
    for ctx in [Context::Draw, Context::Plot, Context::Chart, Context::Graph] {
        assert!(lookup(ctx, "with").is_some());
        let arg = lookup(ctx, "with").unwrap().option("color").unwrap();
        for color in PALETTE {
            arg.validate(color).unwrap();
        }
    }
}

#[test]
fn theme_dependent_options_do_not_advertise_legacy_values_as_fixed_defaults() {
    for (context, name, key) in [
        (Context::Document, "page", "template"),
        (Context::Document, "page", "margin"),
        (Context::Draw, "line", "stroke"),
        (Context::Draw, "line", "color"),
        (Context::Graph, "node", "color"),
        (Context::Plot, "function", "thickness"),
    ] {
        let option = lookup(context, name).unwrap().option(key).unwrap();
        assert!(option.default.is_none(), "{name}.{key}");
    }
}

#[test]
fn submission_fields_are_validated_and_excluded_from_theme_defaults() {
    for (name, field, good, bad) in [
        (
            "author",
            "orcid",
            r#""0000-0002-1694-233X""#,
            r#""0000-0002-1694-2331""#,
        ),
        ("author", "email", r#""first+last@example.org""#, r#""a@""#),
        ("author", "corresponding", "true", "yes"),
        ("title", "doi", r#""10.1234/alpha""#, r#""10.1234/""#),
        ("title", "conference", r#""Science""#, r#""  ""#),
    ] {
        let option = command(name).unwrap().option(field).unwrap();
        option.validate(good).unwrap();
        assert!(option.validate(bad).is_err());
        assert!(!option.is_theme_property());
        assert!(visual_field(field).is_none());
    }
}
