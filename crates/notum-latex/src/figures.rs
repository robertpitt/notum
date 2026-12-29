//! Collect print-ready artwork independently of its caption and the surrounding page.
use crate::{Project, Result};
use notum_assets::Artwork;
use notum_layout::{FigureFonts, Resources};
use notum_model::Paper;
use std::{collections::BTreeMap, path::PathBuf};

// Each PDF can expand well beyond the size of the drawing instructions.
const MAX_FIGURE_BYTES: usize = 256 << 20;

pub(crate) fn collect(paper: &Paper, resources: &Resources, out: &mut Project) -> Result<()> {
    let mut sheet = paper.opening_geometry();
    let mut fonts = None;
    let faces = std::env::var_os("NOTUM_FONT_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    let mut remaining = MAX_FIGURE_BYTES;
    let mut pngs = BTreeMap::<&str, String>::new();
    for (index, block) in paper.blocks.iter().enumerate() {
        if let Some(next) = block
            .page_change
            .as_ref()
            .and_then(|change| change.geometry)
        {
            sheet = next;
        }
        if block.kind != "figure" {
            continue;
        }

        let line = block.line.unwrap_or(1);
        let (name, bytes) = if let Some((source, _)) = &block.image
            && let Artwork::Png { image, .. } = &resources.image(source)?.artwork
        {
            // The same compressed PNG can be reused at different widths.
            if let Some(name) = pngs.get(source.as_str()) {
                out.figure_files.insert(index, name.clone());
                continue;
            }
            let name = format!("figure-{index}.png");
            pngs.insert(source, name.clone());
            (name, image.bytes().to_vec())
        } else {
            let fonts = match &fonts {
                Some(f) => f,
                None => fonts.insert(FigureFonts::for_project(
                    &paper.font,
                    &paper.math_font,
                    &resources.fonts,
                )?),
            };
            let pdf = fonts
                .standalone(block, resources, paper, sheet)
                .and_then(|page| {
                    notum_pdf::export_placed_prepared(
                        &[page],
                        &faces,
                        notum_pdf::Profile::Standard,
                        &resources.fonts,
                    )
                })
                .map_err(|err| format!("line {line}: could not export figure: {err}"))?;
            (format!("figure-{index}.pdf"), pdf)
        };
        remaining = remaining
            .checked_sub(bytes.len())
            .ok_or_else(|| format!("line {line}: LaTeX project figures exceed 256 MiB"))?;
        out.figure_files.insert(index, name.clone());
        out.files.insert(name, bytes);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn figures(source: &str) -> Result<Project> {
        let paper = notum_parser::parse_spanned(source)?.paper;
        let resources = Resources::load(&paper, Path::new("."))?;
        let mut project = Project::default();
        collect(&paper, &resources, &mut project)?;
        Ok(project)
    }

    #[test]
    fn reuses_original_png_bytes_at_different_widths() -> Result<()> {
        let uri = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGM4kWIEAANWAV/oF4RSAAAAAElFTkSuQmCC";
        let project = figures(&format!(
            r#"@figure("{uri}") {{ First }}
@figure("{uri}", width: 50%) {{ Second }}"#
        ))?;
        assert_eq!(project.files.len(), 1);
        assert_eq!(project.figure_files[&0], project.figure_files[&1]);
        let Artwork::Png { image, .. } = notum_assets::figure(Path::new("."), uri)?.artwork else {
            panic!("expected a PNG");
        };
        assert_eq!(project.files["figure-0.png"], image.bytes());
        Ok(())
    }

    #[test]
    fn drawing_errors_include_the_manuscript_line() {
        let error = figures("Before.\n@draw { @circle((20,20), -1) }")
            .err()
            .unwrap();
        assert!(error.to_string().contains("line 2"), "{error}");
    }

    #[test]
    fn standalone_chart_omits_caption_and_padding() -> Result<()> {
        let paper = notum_parser::parse_spanned(
            r#"@data(id: times) {
    Step | Minutes
    Prep | 6
    Test | 4
}
@chart(data: times, width: 50%, height: 50mm, caption: "Timing", alt: "Duration") {
    @bar("Minutes")
}"#,
        )?
        .paper;
        let resources = Resources::load(&paper, Path::new("."))?;
        let fonts = FigureFonts::for_families(&paper.font, &paper.math_font)?;
        let sheet = paper.opening_geometry();
        let page = fonts.standalone(&paper.blocks[0], &resources, &paper, sheet)?;
        let mm = 72. / 25.4;
        assert!((page.width - (sheet.width_mm - 2. * sheet.margin_x_mm) * mm / 2.).abs() < 1e-6);
        assert!((page.height - 50. * mm).abs() < 1e-6);
        assert_eq!(page.lines.len(), 1);
        assert_eq!(page.lines[0].label, "Duration");
        Ok(())
    }

    #[test]
    fn exports_prepared_vectors_and_native_labels_without_pagination() -> Result<()> {
        let project = figures(
            r#"@title { Results }
@figure("data:image/svg+xml;base64,PHN2ZyB3aWR0aD0iODAiIGhlaWdodD0iMTIiIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyI+PHJlY3Qgd2lkdGg9IjgwIiBoZWlnaHQ9IjEyIi8+PC9zdmc+") { Black bar }
@graph(direction: right, caption: "Steps") {
    Prep -> Test
}
@draw(alt: "Scale") {
    @line((0,0), (80,0))
    @label((40,25), "$x_1$")
}
@plot(domain: -2..=2, range: -1..=1, height: 40mm) {
    @function(sin(x))
}
@data(id: times) {
    Step | Minutes
    Prep | 6
    Test | 4
}
@chart(data: times, caption: "Timing") {
    @bar("Minutes")
}"#,
        )?;
        assert_eq!(project.files.len(), 5);
        for i in 1..=5 {
            let name = format!("figure-{i}.pdf");
            assert_eq!(project.figure_files[&i], name);
            let pdf = &project.files[&name];
            assert!(pdf.starts_with(b"%PDF-"));
            // All these inputs use opaque paths. No page or figure bitmap.
            assert!(!pdf.windows(6).any(|bytes| bytes == b"/Image"));
        }
        Ok(())
    }
}
