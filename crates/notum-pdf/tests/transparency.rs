//! Inspect the page resource and its use, including graphics-state restoration.
use lopdf::Document;
use std::path::Path;

fn page(shapes: &str) -> String {
    format!(
        r#"<svg width="100pt" height="100pt">
      <g data-role="vector">
        <svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">{shapes}</svg>
      </g>
    </svg>"#
    )
}

#[test]
fn simple_opacity_stays_vector_and_local_to_each_paint() -> Result<(), Box<dyn std::error::Error>> {
    let pages = [
        page(
            r#"
            <g opacity=".5"><rect width="25" height="25" fill-opacity=".5"/></g>
            <rect x="25" width="25" height="25" fill-opacity=".25"/>
            <path d="M0 50h90" stroke="red" stroke-opacity=".75" fill="none"/>
            <rect y="55" width="25" height="25" fill-opacity=".25" stroke="blue" stroke-opacity=".75"/>
            <rect x="50" y="60" width="25" height="25"/>
        "#,
        ),
        page(r#"<rect width="20" height="20"/>"#),
    ];
    let bytes = notum_pdf::export(&pages, Path::new(""))?;
    let doc = Document::load_mem(&bytes)?;
    let ids = doc.get_pages();
    let resources = doc.get_dict_in_dict(doc.get_dictionary(ids[&1])?, b"Resources")?;
    let states = doc.get_dict_in_dict(resources, b"ExtGState")?;
    assert_eq!(states.len(), 3);
    let mut stack = vec![];
    let mut alpha = (1., 1.);
    let mut paints = vec![];
    for op in doc.get_and_decode_page_content(ids[&1])?.operations {
        match op.operator.as_str() {
            "q" => stack.push(alpha),
            "Q" => alpha = stack.pop().expect("unbalanced graphics state"),
            "gs" => {
                let state = states.get(op.operands[0].as_name()?)?.as_dict()?;
                assert!(state.has_type(b"ExtGState"));
                alpha = (state.get(b"ca")?.as_float()?, state.get(b"CA")?.as_float()?);
            }
            "Do" => panic!("simple opacity rasterised"),
            "f" | "S" | "B" => paints.push(alpha),
            _ => (),
        }
    }
    assert!(stack.is_empty());
    assert_eq!(
        paints,
        [(0.25, 1.), (0.25, 1.), (1., 0.75), (0.25, 0.75), (1., 1.)]
    );
    let other = doc.get_dict_in_dict(doc.get_dictionary(ids[&2])?, b"Resources")?;
    assert!(!other.has(b"ExtGState"));
    Ok(())
}

#[test]
fn overlapping_paints_keep_group_compositing() -> Result<(), Box<dyn std::error::Error>> {
    let pages = [
        page(
            r#"<g opacity=".5"><circle cx="25" cy="25" r="20"/><circle cx="45" cy="25" r="20"/></g>"#,
        ),
        page(
            r#"<rect x="10" y="10" width="40" height="40" opacity=".5" fill="red" stroke="blue" stroke-width="8"/>"#,
        ),
    ];
    let doc = Document::load_mem(&notum_pdf::export(&pages, Path::new(""))?)?;
    for id in doc.get_pages().into_values() {
        let resources = doc.get_dict_in_dict(doc.get_dictionary(id)?, b"Resources")?;
        assert!(!resources.has(b"ExtGState"));
        let images = doc.get_dict_in_dict(resources, b"XObject")?;
        let img = doc
            .get_object(images.get(b"I0")?.as_reference()?)?
            .as_stream()?;
        let mask = doc
            .get_object(img.dict.get(b"SMask")?.as_reference()?)?
            .as_stream()?;
        // Applying .5 independently to both paints would darken their overlap.
        assert!(matches!(
            mask.get_plain_content()?.into_iter().max(),
            Some(127 | 128)
        ));
    }
    Ok(())
}
