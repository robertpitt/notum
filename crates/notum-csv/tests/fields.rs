use notum_csv::Fields;
use std::borrow::Cow;

#[test]
fn csv_offsets_refer_to_authored_utf8_even_for_escaped_names() {
    let source = "\u{feff}\n\r\n  café\u{2003},\" 緑, blue \",\"Count \"\"A\"\"\"\r\na,,c\r";
    let mut fields = Fields::csv(source);
    for (text, spelling, end) in [
        ("café", "café", false),
        ("緑, blue", "緑, blue", false),
        ("Count \"A\"", "Count \"\"A\"\"", true),
        ("a", "a", false),
        ("", "", false),
        ("c", "c", true),
    ] {
        let field = fields.next().unwrap();
        assert_eq!(field.text, text);
        assert_eq!(&source[field.span], spelling);
        assert_eq!(field.end_record, end);
        assert_eq!(matches!(field.text, Cow::Borrowed(_)), text == spelling);
    }
    assert!(fields.next().is_none());
}

#[test]
fn quoted_boundaries_match_permissive_project_inputs() {
    for (source, expected) in [
        ("\r\n\n\r", &[][..]),
        (
            ",\n\r\n,",
            &[("", false), ("", true), ("", false), ("", true)],
        ),
        (
            "\"left\r\nright\",end",
            &[("left\r\nright", false), ("end", true)],
        ),
        ("\"x,y\n  ", &[("x,y", true)]),
        ("\"a\"\"b\"c ,d", &[("a\"bc", false), ("d", true)]),
        ("\"\"  x", &[("x", true)]),
        (" \"a,b\" ", &[("\"a", false), ("b\"", true)]),
        ("\"x\"\"\"", &[("x\"", true)]),
    ] {
        let mut fields = Fields::csv(source);
        for &(text, end) in expected {
            let field = fields.next().unwrap();
            assert_eq!(
                (field.text.as_ref(), field.end_record),
                (text, end),
                "{source:?}"
            );
            assert!(source.get(field.span).is_some());
        }
        assert!(fields.next().is_none(), "{source:?}");
    }
}

#[test]
fn pipes_never_apply_csv_quoting() {
    let source = "\u{feff} \"a|b\" | café,\r\n  \r末|";
    let fields: Vec<_> = Fields::pipe(source)
        .map(|f| (&source[f.span], f.end_record))
        .collect();
    assert_eq!(
        fields,
        [
            ("\"a", false),
            ("b\"", false),
            ("café,", true),
            ("", true),
            ("末", false),
            ("", true)
        ]
    );
}
