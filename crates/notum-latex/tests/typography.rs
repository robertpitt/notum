use notum_latex::{Options, Template, export};
use notum_parser::parse_spanned;
use std::path::Path;

fn export_prose(template: Template, body_only: bool) -> String {
    let paper = parse_spanned(
        "First line. See @literal { tiny }.\n\nUse @literal { \\underbrace } to group terms.\n\nOrdinary prose.",
    )
    .unwrap()
    .paper;
    export(
        &paper,
        Path::new("."),
        Options {
            template,
            body_only,
        },
    )
    .unwrap()
    .source
}

#[test]
fn typewriter_line_breaking_is_scoped_to_its_paragraph() {
    for template in [Template::Article, Template::Report, Template::Book] {
        let tex = export_prose(template, false);
        let (before, rest) = tex.split_once(r"{\setlength{\rightskip}").unwrap();
        let (code, after) = rest.split_once(r"\par}").unwrap();
        assert!(before.contains("First line."));
        assert!(code.contains(r"\setlength{\emergencystretch}"));
        assert!(code.contains(r"\texttt{\textbackslash{}underbrace}"));
        assert!(after.contains("Ordinary prose."));
        assert_eq!(tex.matches(r"\rightskip").count(), 1);
    }
}

#[test]
fn body_exports_leave_paragraph_settings_alone() {
    for (template, body_only) in [
        (Template::Article, true),
        (Template::Acm, true),
        (Template::Ieee, true),
    ] {
        let tex = export_prose(template, body_only);
        assert!(tex.contains(r"\texttt"));
        assert!(!tex.contains(r"\emergencystretch"));
        assert!(!tex.contains(r"\rightskip"));
    }
}

#[test]
fn narrow_columns_wrap_code_and_split_wide_displays_at_explicit_gaps() {
    let paper = parse_spanned(
        r#"@code { short }
@code { long line of code with spaces and a literal % sign }
@equation(tag: "Cost") { \begin{array}{cccc}1&2&3&4\end{array} \qquad x=4 }"#,
    )
    .unwrap()
    .paper;
    for template in [Template::Article, Template::Ieee, Template::Acm] {
        let tex = export(
            &paper,
            Path::new("."),
            Options {
                template,
                body_only: false,
            },
        )
        .unwrap()
        .source;
        let narrow = template != Template::Article;
        assert_eq!(
            tex.matches(r"\begin{verbatim}").count(),
            if narrow { 1 } else { 2 }
        );
        assert_eq!(tex.contains(r"literal \% sign"), narrow);
        assert_eq!(tex.contains(r"\begin{gathered}\begin{array}"), narrow);
        assert_eq!(tex.matches(r"\tag{Cost}").count(), 1);
        assert_eq!(
            export_prose(template, false).matches(r"\rightskip").count(),
            if narrow { 2 } else { 1 }
        );
    }
}

#[test]
fn long_url_and_code_break_only_in_visible_runs() {
    let url = format!("https://example.com/{}", "abcde-".repeat(24));
    let name = "DATA".repeat(32);
    let input = format!(
        "@link(\"{url}\") {{ {url} }}\n\n{url}\n\n@literal {{ {name} }}\n\n@code {{ {name} }}"
    );
    let paper = parse_spanned(&input).unwrap().paper;
    let tex = export(&paper, Path::new("."), Options::default())
        .unwrap()
        .source;
    assert!(tex.contains(&format!("\\href{{{url}}}")));
    assert_eq!(tex.matches(&url).count(), 1);
    assert!(!tex.contains(r"\begin{verbatim}"));
    let visible = tex.replace(r"\allowbreak{}", "");
    assert_eq!(visible.matches(&url).count(), 3);
    assert_eq!(visible.matches(&name).count(), 2);
}

#[test]
fn wide_equations_measure_and_split_only_top_level_operators() {
    let sum = vec!["a_i"; 36].join("+");
    let input = format!(
        "@equation(id: total, tag: \"T\") {{ X={sum} }}\n@equation {{ \\frac{{{sum}}}{{x}} }}"
    );
    let paper = parse_spanned(&input).unwrap().paper;
    let tex = export(&paper, Path::new("."), Options::default())
        .unwrap()
        .source;
    assert!(tex.contains(r"\ifdim\wd\NotumFormula"));
    assert!(tex.contains(r"\NotumFit{\begin{gathered}"));
    assert_eq!(tex.matches(r"\begin{gathered}").count(), 1);
    assert!(tex.contains(r"\NotumFit{\frac{"));
    assert_eq!(tex.matches(r"\label{total}").count(), 1);
    assert_eq!(tex.matches(r"\tag{T}").count(), 1);
    assert_eq!(tex.matches("a_{i}").count(), 72);
}
