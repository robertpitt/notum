use lopdf::Document;
use notum_pdf::export;
use std::path::Path;

#[test]
fn tagged_lists_and_code_keep_the_https_action_including_its_fragment() {
    let svg = r##"<svg width="200pt" height="200pt">
      <g data-block="setup" data-kind="subsection"><g transform="scale(0.012 -0.012)"><use href="#f0-27"/></g></g>
      <g data-block="list-1-item-1" data-kind="ordered-item">
        <a href="https://example.org/path?a=1&amp;b=2#setup"><g transform="scale(0.012 -0.012)"><use href="#f0-27"/></g></a>
      </g>
      <g data-block="list-1-item-1" data-kind="ordered-item"><g transform="scale(0.012 -0.012)"><use href="#f0-27"/></g></g>
      <g data-block="list-1-item-2" data-kind="ordered-item"><g transform="scale(0.012 -0.012)"><use href="#f0-27"/></g></g>
      <g data-block="code-1" data-kind="code"><g data-logical="  @" transform="scale(0.012 -0.012)"><use href="#f0-27"/></g></g>
      </svg>"##;
    let faces = Path::new("");
    let bytes = export(&[svg.into()], faces).unwrap();
    let pdf = Document::load_mem(&bytes).unwrap();
    let page = pdf.get_pages()[&1];
    let links = pdf.get_page_annotations(page).unwrap();
    assert_eq!(links.len(), 1);
    let action = links[0].get(b"A").unwrap().as_dict().unwrap();
    assert_eq!(action.get(b"S").unwrap().as_name().unwrap(), b"URI");
    assert_eq!(
        action.get(b"URI").unwrap().as_str().unwrap(),
        b"https://example.org/path?a=1&b=2#setup"
    );
    let content = String::from_utf8(pdf.get_page_content(page).unwrap()).unwrap();
    assert!(content.contains("/ActualText <FEFF002000200040>"));
    for (name, count) in [("H3", 1), ("L", 1), ("LI", 2), ("LBody", 2), ("Code", 1)] {
        assert_eq!(
            pdf.objects
                .values()
                .filter_map(|o| o.as_dict().ok()?.get(b"S").ok()?.as_name().ok())
                .filter(|role| *role == name.as_bytes())
                .count(),
            count,
            "{name}"
        );
    }
    assert!(
        export(
            &[svg.replace("https://example.org", "https://evil.org@example.org")],
            faces
        )
        .is_err()
    );
}
