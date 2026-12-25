use notum_session::Session;
use notum_svg::{Document, Result};
use std::path::Path;

#[test]
fn edit_crop_width_and_geometry_then_undo() -> Result<()> {
    let original = r#"@page(custom, width: 76.2mm, height: 101.6mm, margin: 8mm)
@draw(bleed: left, alt: "Two circles") {
    @canvas(width: 432, height: 288)
    @circle((86,90),37,fill: red)
    @circle((324,90),37,fill: blue)
}
@paragraph { Overlay }
@pagebreak
Normal."#;
    let right = original.replace("left", "right");
    let wide = original.replace("left", "spread");
    let edit = wide.replace("red", "gold");
    let dir = Path::new(".");
    let mut session = Session::with_source_map();
    let mut prior = vec![];
    for src in [original, &right, &wide, &edit, &wide, original] {
        session.update(src, dir)?;
        let clean = Document::from_source(src, dir)?;
        assert!(session.document().unwrap().pages == clean.pages);
        let preview = session.preview(1)?.to_vec();
        assert!(preview == clean.preview(1)? && preview != prior);
        let art = &session.locations()[0];
        assert_eq!((art.x, art.y, art.width, art.height), (0., 0., 1., 1.));
        let overlay = &session.locations()[1];
        let width = if src.contains("spread") { 152.4 } else { 76.2 };
        assert!((overlay.x - 8. / width).abs() < 0.0001);
        assert!(session.update(&src.replace("37,", "-1,"), dir).is_err());
        assert!(session.preview(1)? == preview);
        prior = preview;
    }
    Ok(())
}
