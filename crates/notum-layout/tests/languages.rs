use notum_layout::typeset;
use notum_parser::parse_spanned;
use roxmltree::Document;
use std::path::Path;

#[test]
fn mixed_script_lines_preserve_paragraph_direction_and_text() {
    let arabic = "وقت الانتظار هو 12 دقيقة للمائدة رقم 15";
    let chinese = "两道菜同时开始，第一道菜需要等待六分钟。".repeat(4);
    let src = format!(
        "@page(custom, width: 82mm, height: 240mm, margin: 14mm)\n@paragraph(lang: \"ar\") {{ {arabic} }}\n@paragraph(lang: \"zh-Hans\") {{ {chinese} }}"
    );
    let paper = parse_spanned(&src).unwrap().paper;
    let pages = typeset(paper, Path::new("."), Path::new("")).unwrap();
    let xml = Document::parse(&pages[0]).unwrap();
    let mut lines = [vec![], vec![]];
    for row in xml
        .descendants()
        .filter(|n| n.attribute("data-kind") == Some("p"))
    {
        let group = row.first_element_child().unwrap();
        let label = row.attribute("aria-label").unwrap();
        match group.attribute("lang") {
            Some("ar") => {
                assert_eq!(group.attribute("data-direction"), Some("rtl"));
                lines[0].push(label);
            }
            Some("zh-Hans") => {
                assert!(!label.starts_with(['，', '。']) && !label.ends_with('-'));
                lines[1].push(label);
            }
            lang => panic!("unrecognised language {lang:?}"),
        }
    }
    assert!(lines.iter().all(|x| x.len() > 1));
    assert_eq!(lines[0].join(" "), arabic);
    assert_eq!(lines[1].concat(), chinese);
    assert!(parse_spanned("@paragraph(lang: \"bad!\") { test }").is_err());
}
