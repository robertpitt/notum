use notum_latex::{Options, Template, export};
use notum_parser::parse_spanned;
use std::path::Path;

fn tex(src: &str, template: Template) -> String {
    let paper = parse_spanned(src).unwrap().paper;
    export(
        &paper,
        Path::new("."),
        Options {
            template,
            ..Options::default()
        },
    )
    .unwrap()
    .source
}

#[test]
fn decimal_columns_keep_numbers_and_reserve_missing_digits() {
    let src = "@table(align: [left, decimal, right]) {\nItem | Price | Value\nA | 21 | 21\nB | 3.5 | 3.5\nC | 2.591 | 2.591\n}";
    let s = tex(src, Template::Article);
    assert!(s.contains(r"\begin{tabular}{lrr}"));
    assert!(s.contains(r"A & 21\hphantom{.000} & 21 "));
    assert!(s.contains(r"B & 3.5\hphantom{00} & 3.5 "));
    assert!(s.contains("C & 2.591 & 2.591 "));
    assert!(!s.contains("longtable") && !s.contains(r"\usepackage{array}"));
}

#[test]
fn prose_and_spans_wrap_at_the_destination_width() {
    let src = r#"@table(widths: [20%, 1fr, 3fr], rich: true) {
Group | @span(2) { Sources }
@rows(2) { *Tea* } | Old | Description of a sample, including samples from **three** laboratories over several years.
New | A value of $x$.
}"#;
    for template in [Template::Article, Template::Ieee, Template::Acm] {
        let s = tex(src, template);
        assert!(s.contains(r"\usepackage{array}"));
        assert!(s.contains(r"\multicolumn{2}"));
        assert!(s.contains(r"\linewidth-2\tabcolsep"));
        assert!(s.contains(r"\multirow{2}{=}{\emph{Tea}}"));
        assert!(s.contains(r"years. \\*"));
        assert!(s.contains(r"\textbf{three}"));
        assert!(s.contains("A value of $x$."));
        assert_eq!(s.contains(r"\begin{table*}"), template != Template::Article);
    }
}

#[test]
fn repeated_heads_keep_one_label_and_all_records() {
    let mut input =
        String::from("@table(id: measurements, caption: \"Readings\") {\nTrial | Value\n");
    for i in 0..80 {
        input.push_str(&format!("Sample-{i} | {i}.5\n"));
    }
    input.push_str("}\n\nSee @ref(measurements).");
    for template in [
        Template::Article,
        Template::Book,
        Template::Ieee,
        Template::Acm,
    ] {
        let s = tex(&input, template);
        assert_eq!(s.matches(r"\caption{Readings}").count(), 1);
        assert_eq!(s.matches(r"\label{measurements}").count(), 1);
        assert_eq!(s.matches("Sample-").count(), 80);
        assert!(s.matches(r"\textbf{Trial}").count() > 1);
        if matches!(template, Template::Ieee | Template::Acm) {
            assert!(!s.contains("longtable"));
            assert_eq!(
                s.matches(r"\begin{table*}").count(),
                s.matches(r"\textbf{Trial}").count()
            );
            assert_eq!(s.contains(r"\clearpage"), template == Template::Acm);
            assert!(s.contains(r"\ref{measurements} (continued)"));
        } else {
            assert!(s.contains(r"\begin{longtable}"));
            assert!(s.contains(r"\endfirsthead"));
            assert!(s.contains(r"\endhead"));
        }
    }
}
