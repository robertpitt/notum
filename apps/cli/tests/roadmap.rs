//! End-to-end editorial changes to the four publishing projects.
use notum_latex::{Options, Settings, Template};
use notum_session::Session;
use notum_svg::{Document, Project, Result, font_dir};
use roxmltree::Document as Xml;
use std::{
    fs,
    path::{Path, PathBuf},
};

// Change real dependencies on disk without touching the checked-in examples.
struct Copy(PathBuf);

impl Copy {
    fn new(name: &str) -> Result<Self> {
        let dest = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("publication-{name}-{}", std::process::id()));
        fs::create_dir(&dest)?;
        let copy = Self(dest);
        for entry in fs::read_dir(Path::new("tests/fixtures/roadmap").join(name))? {
            let file = entry?;
            fs::copy(file.path(), copy.0.join(file.file_name()))?;
        }
        Ok(copy)
    }

    fn read(&self, file: &str) -> Result<String> {
        Ok(fs::read_to_string(self.0.join(file))?)
    }

    fn write(&self, file: &str, data: &str) -> Result<()> {
        Ok(fs::write(self.0.join(file), data)?)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Edition {
    pages: Vec<String>,
    html: String,
    pdf: Vec<u8>,
    tex: notum_latex::Project,
}

impl Edition {
    fn same_as(&self, other: &Self) -> Result<()> {
        assert!(self.pages == other.pages, "fixed pages changed");
        assert!(self.html == other.html, "reading edition changed");
        assert!(self.pdf == other.pdf, "PDF changed");
        assert!(self.tex.zip()? == other.tex.zip()?, "LaTeX project changed");
        Ok(())
    }

    fn article(&self) -> Xml<'_> {
        let start = self.html.find("<main ").unwrap();
        let end = self.html.find("</body>").unwrap();
        Xml::parse(&self.html[start..end]).unwrap()
    }
}

fn build(dir: &Copy, editor: &mut Session, source: &str, template: Template) -> Result<Edition> {
    let base = &dir.0;
    let update = editor.update(source, base)?;
    let (_, clean) = Project::parse(source, base)?;
    let parsed = editor.parsed().unwrap();
    let html = notum_html::export(&clean, base)?;
    assert!(html == notum_html::export(parsed, base)?, "stale HTML");
    let tex = notum_latex::export_with(
        &parsed.paper,
        base,
        &Settings {
            options: Options {
                template,
                body_only: false,
            },
            split: template == Template::Book,
            ..Default::default()
        },
    )?;
    let (doc, report) = Document::for_output(clean, base, true)?;
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let cached = editor.document().unwrap();
    assert_eq!(update.pages, doc.pages.len());
    for (i, page) in doc.pages.iter().enumerate() {
        assert!(cached.pages[i] == *page, "stale SVG page {}", i + 1);
    }
    assert!(!editor.locations().is_empty());
    for loc in editor.locations() {
        assert!((1..=update.pages).contains(&loc.page));
        assert!(source.get(loc.span.clone()).is_some());
    }
    let pdf = notum_pdf::export_placed(&report.pages, &font_dir())?;
    assert!(
        pdf == notum_pdf::export(&cached.pages, &font_dir())?,
        "PDF adapters differ"
    );
    let edition = Edition {
        pages: doc.pages,
        html,
        pdf,
        tex,
    };
    let article = edition.article();
    for link in article.descendants().filter(|n| n.has_tag_name("a")) {
        if let Some(id) = link.attribute("href").and_then(|h| h.strip_prefix('#')) {
            assert!(
                article.descendants().any(|n| n.attribute("id") == Some(id)),
                "broken HTML link #{id}"
            );
        }
    }
    Ok(edition)
}

fn reject(dir: &Copy, editor: &mut Session, bad: &str, last: &Edition) -> Result<()> {
    let n = last.pages.len();
    let preview = editor.preview(n)?.to_vec();
    let locations = editor.locations().to_vec();
    assert!(editor.update(bad, &dir.0).is_err());
    assert!(editor.document().unwrap().pages == last.pages);
    assert!(editor.preview(n)? == preview);
    assert_eq!(editor.locations(), locations);
    Ok(())
}

#[test]
fn paper_reorders_citations_moves_results_and_removes_the_extra_sheet() -> Result<()> {
    let dir = Copy::new("paper")?;
    let mut editor = Session::with_source_map();
    let source = dir.read("main.notum")?;
    let original = build(&dir, &mut editor, &source, Template::Article)?;
    assert_eq!(original.pages.len(), 3);
    let front = &original.pages[0];
    assert!(front.contains(r#"data-col="2" data-kind="proof""#));
    assert!(front.contains("Two sampling schedules over six seconds"));
    assert!(front.contains(r#"href="notum-3.svg#bib-Smith_2020""#));
    assert!(front.contains(r#"id="results""#));
    assert!(
        original
            .html
            .contains(r##"href="#bib-Smith_2020">[1, p. 3]"##)
    );
    assert!(original.html.contains(r##"href="#bib-Jones">[2]"##));
    assert!(!original.html.contains("bib-Diaz"));
    let chart = Xml::parse(front)?;
    let data = chart
        .descendants()
        .find(|n| n.attribute("data-role") == Some("chart-data"))
        .unwrap();
    let points: Vec<Vec<String>> = serde_json::from_str(data.text().unwrap())?;
    assert_eq!(points[1], ["1", "60"]);
    assert_eq!(points.last().unwrap().as_slice(), ["12", "5"]);
    for page in &original.pages[1..] {
        assert!(page.contains("Minute | 1 second | 2 seconds | 3 seconds | 4 seconds"));
    }
    assert!(original.pages[2].contains("42 | 2520 | 1260 | 840 | 630"));
    for fragment in [
        r"\title{A clock for the sampling bench}",
        "Statistics, Example University",
        r"\frac{1}{t}",
        r"\begin{proof}",
        r"\label{timeline}",
        r"\begin{longtable}",
        r"\ref{log}",
    ] {
        assert!(
            original.tex.source.contains(fragment),
            "missing editable {fragment}"
        );
    }

    let edit = source
        .replace(
            "@columns(",
            "We first calibrated the timer [@Diaz].\n@columns(",
        )
        .replace("@section(id: results)", "@pagebreak\n@section(id: results)")
        .replace("style: ieee", "style: apa");
    let changed = build(&dir, &mut editor, &edit, Template::Article)?;
    assert_eq!(changed.pages.len(), 4);
    assert!(changed.pages[1].contains(r#"id="results""#));
    assert!(changed.html.contains(r##"href="#bib-Diaz">Díaz, 2019"##));
    assert!(changed.html.contains("Smith &amp; Brown, 2020, p. 3"));
    assert!(changed.html.contains("<mfrac "));
    let keys: Vec<_> = changed
        .article()
        .descendants()
        .filter(|n| n.attribute("role") == Some("doc-biblioref"))
        .map(|n| n.attribute("href").unwrap().to_owned())
        .collect();
    assert_eq!(
        keys,
        [
            "#bib-Diaz",
            "#bib-Smith_2020",
            "#bib-Jones",
            "#bib-Smith_2020"
        ]
    );
    assert_eq!(changed.tex.cited_keys.len(), 3);
    reject(
        &dir,
        &mut editor,
        &edit.replace("@Diaz", "@Missing"),
        &changed,
    )?;
    build(&dir, &mut editor, &edit, Template::Article)?.same_as(&changed)?;
    build(&dir, &mut editor, &source, Template::Article)?.same_as(&original)?;
    assert!(editor.preview(4).is_err());
    Ok(())
}

fn check_book(book: &Edition, chapters: [(&str, &str, usize); 4], index: [&str; 6]) -> Result<()> {
    let contents = &book.pages[1];
    let last = book.pages.last().unwrap();
    let article = book.article();
    for (i, (id, title, page)) in chapters.into_iter().enumerate() {
        let number = i + 1;
        assert_eq!(page % 2, 1);
        assert!(contents.contains(&format!("Chapter {number} — {title} {page}")));
        assert!(contents.contains(&format!("notum-{page}.svg#{id}")));
        let opener = &book.pages[page - 1];
        assert!(opener.contains(&format!("Chapter {number} {title}")));
        assert!(opener.contains(&format!(r#"id="footnote-{number}""#)));
        assert!(opener.contains(&format!(r##"href="#footnote-{number}""##)));
        let heading = article
            .descendants()
            .find(|n| n.attribute("id") == Some(id))
            .unwrap();
        assert_eq!(
            heading.text().unwrap(),
            format!("Chapter\u{a0}{number} {title}")
        );
        let chapter = book
            .tex
            .files
            .iter()
            .find(|(path, _)| path.starts_with(&format!("chapters/{number:02}-")))
            .unwrap();
        assert!(
            book.tex
                .source
                .contains(&format!(r"\input{{{}}}", chapter.0))
        );
        let text = std::str::from_utf8(chapter.1)?;
        assert!(text.contains(&format!(r"\chapter{{{title}}}\label{{{id}}}")));
        assert!(text.contains(r"\footnote{"));
    }
    assert_eq!(book.html.matches(r#"role="doc-backlink""#).count(), 4);
    for (i, page) in book.pages.iter().enumerate().skip(1) {
        let xml = Xml::parse(page)?;
        let headers: Vec<_> = xml
            .descendants()
            .filter_map(|n| n.attribute("aria-label"))
            .take(2)
            .collect();
        assert_eq!(
            headers[1 - i % 2],
            (i + 1).to_string(),
            "wrong outside folio"
        );
    }
    let xml = Xml::parse(last)?;
    let terms: Vec<_> = xml
        .descendants()
        .filter(|n| n.attribute("data-kind") == Some("index-entry"))
        .filter_map(|n| n.attribute("aria-label"))
        .collect();
    assert_eq!(terms, index);
    assert!(last.contains("Drawing on the circle"));
    assert!(contents.contains(&format!(
        "Appendix A — Measuring chords {}",
        book.pages.len() - 1
    )));
    Ok(())
}

#[test]
fn book_reflows_after_moving_renaming_and_shortening_a_chapter() -> Result<()> {
    let dir = Copy::new("book")?;
    let mut editor = Session::with_source_map();
    let source = dir.read("main.notum")?;
    let original = build(&dir, &mut editor, &source, Template::Book)?;
    assert_eq!(original.pages.len(), 108);
    check_book(
        &original,
        [
            ("pairs", "Thirteen pairs", 3),
            ("triples", "Triangles in a ring", 29),
            ("square", "Seven squares", 55),
            ("prime", "A prime ring", 81),
        ],
        [
            "Chords 107",
            "Composite rings 3, 29, 55",
            "Diameters 3, 55",
            "Prime rings 81",
            "Squares 68",
            "Triangles 29, 46",
        ],
    )?;
    let chapter = dir.read("square.notum")?;
    let cut = chapter
        .replace("Seven squares", "Quarter turns")
        .replace("@plates(28, count: 12)", "@plates(28, count: 11)");
    dir.write("square.notum", &cut)?;
    let moved = source.replace("@include(\"square.notum\")\n", "").replace(
        "@include(\"pairs.notum\")",
        "@include(\"square.notum\")\n@include(\"pairs.notum\")",
    );
    let changed = build(&dir, &mut editor, &moved, Template::Book)?;
    assert_eq!(changed.pages.len(), 106);
    check_book(
        &changed,
        [
            ("square", "Quarter turns", 3),
            ("pairs", "Thirteen pairs", 27),
            ("triples", "Triangles in a ring", 53),
            ("prime", "A prime ring", 79),
        ],
        [
            "Chords 105",
            "Composite rings 3, 27, 53",
            "Diameters 3, 27",
            "Prime rings 79",
            "Squares 16",
            "Triangles 53, 70",
        ],
    )?;
    assert!(!changed.html.contains("Seven squares"));
    assert!(changed.pages[105].contains("notum-16.svg#route28-7"));
    assert!(changed.pages[105].contains("notum-70.svg#route27-9"));
    dir.write("square.notum", &cut.replace("id: square", "id: missing"))?;
    reject(&dir, &mut editor, &moved, &changed)?;
    dir.write("square.notum", &cut)?;
    build(&dir, &mut editor, &moved, Template::Book)?.same_as(&changed)?;
    dir.write("square.notum", &chapter)?;
    build(&dir, &mut editor, &source, Template::Book)?.same_as(&original)
}

fn check_lesson(
    edition: &Edition,
    name: &str,
    amplitude: i32,
    turns: i32,
    height: i32,
) -> Result<()> {
    let slides = name == "slides";
    assert_eq!(edition.pages.len(), if slides { 3 } else { 1 });
    assert!(edition.html.contains(&format!("<strong>1.</strong> The wheel has radius {amplitude} cm. Find the signed height after {turns} quarter turns.")));
    assert!(
        edition
            .html
            .contains("<strong>2.</strong> How far does the point travel vertically")
    );
    let article = edition.article();
    let formula = article
        .descendants()
        .find(|n| n.attribute("id") == Some("wave"))
        .unwrap();
    let tokens: Vec<_> = formula
        .descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(tokens.join(" "), format!("y = {amplitude} sin θ (1)"));
    if slides {
        for (i, word) in ["One turn, one cycle", "Follow the trace", "Try it in pairs"]
            .iter()
            .enumerate()
        {
            assert!(edition.pages[i].contains(word));
        }
    }

    // Compare the plotted geometry with the amplitude in the equation, not just the alt text.
    let page = &edition.pages[usize::from(slides)];
    let xml = Xml::parse(page)?;
    let plot = xml
        .descendants()
        .find(|n| n.attribute("data-role") == Some("plot-data"))
        .unwrap();
    let metadata: serde_json::Value = serde_json::from_str(plot.text().unwrap())?;
    assert_eq!(metadata["range"], "-4..=4");
    assert!(
        metadata["source"]
            .as_str()
            .unwrap()
            .contains(&format!("@function({amplitude}*sin(x)"))
    );
    let svg = &page[plot.parent().unwrap().range()];
    let graph = resvg::usvg::Tree::from_str(svg, &Default::default())?;
    let path_height = |width| {
        graph
            .root()
            .children()
            .iter()
            .find_map(|node| {
                let resvg::usvg::Node::Path(path) = node else {
                    return None;
                };
                (path.stroke()?.width().get() == width).then(|| path.bounding_box().height())
            })
            .unwrap()
    };
    assert!((path_height(2.) / path_height(0.5) - amplitude as f32 / 4.).abs() < 0.001);
    if name == "answers" {
        assert!(
            edition
                .html
                .contains(&format!("signed height is {height} cm."))
        );
        assert!(
            edition
                .html
                .contains(&format!("twice the radius, or {} cm.", amplitude * 2))
        );
        assert!(edition.html.contains("Private speaker notes"));
    } else {
        for secret in [
            "Teacher answer key",
            "Worked solutions",
            "Private speaker notes",
            "show of hands",
            "signed height is",
        ] {
            assert!(!edition.html.contains(secret));
            assert!(!edition.tex.source.contains(secret));
            assert!(edition.pages.iter().all(|page| !page.contains(secret)));
        }
    }
    Ok(())
}

#[test]
fn five_editions_follow_one_lesson_without_leaking_the_key() -> Result<()> {
    let dir = Copy::new("teaching")?;
    let lesson = dir.read("lesson.notum")?;
    let edit = lesson
        .replace("amplitude = 2", "amplitude = 3")
        .replace("turns = 3", "turns = 5");
    let key = dir.read("answers.notum")?;
    for name in ["notes", "exercises", "answers", "handout", "slides"] {
        let mut editor = Session::with_source_map();
        let source = dir.read(&format!("{name}.notum"))?;
        let original = build(&dir, &mut editor, &source, Template::Article)?;
        check_lesson(&original, name, 2, 3, -2)?;
        dir.write("lesson.notum", &edit)?;
        let changed = build(&dir, &mut editor, &source, Template::Article)?;
        check_lesson(&changed, name, 3, 5, 3)?;
        // Editable handoffs include source. Check the archive itself while the
        // answer key and every other edition are still in the same directory.
        let root = format!("{name}.notum");
        let bytes = notum_svg::pack_project(&dir.0.join(&root), &source)?;
        let archive = notum_assets::Package::decode(&bytes)?;
        assert_eq!(archive.files.len(), 2);
        assert_eq!(archive.files[&root], source.as_bytes());
        assert_eq!(archive.files["lesson.notum"], edit.as_bytes());
        if name != "answers" {
            // Remove the teacher file and build from scratch. Compare every byte,
            // including compressed PDF content, SVG metadata and ZIP companions.
            fs::remove_file(dir.0.join("answers.notum"))?;
            build(
                &dir,
                &mut Session::with_source_map(),
                &source,
                Template::Article,
            )?
            .same_as(&changed)?;
            dir.write("answers.notum", &key)?;
        }
        dir.write(
            "lesson.notum",
            &edit.replace("amplitude = 3", "amplitude = unknown"),
        )?;
        reject(&dir, &mut editor, &source, &changed)?;
        dir.write("lesson.notum", &edit)?;
        build(&dir, &mut editor, &source, Template::Article)?.same_as(&changed)?;
        dir.write("lesson.notum", &lesson)?;
        build(&dir, &mut editor, &source, Template::Article)?.same_as(&original)?;
    }
    Ok(())
}

fn check_foldouts(edition: &Edition, width: f64, font: &str, accent: &str) -> Result<()> {
    assert_eq!(edition.pages.len(), 4);
    let pdf = lopdf::Document::load_mem(&edition.pdf)?;
    let ids = pdf.get_pages();
    assert_eq!(ids.len(), 4);
    for (i, svg) in edition.pages.iter().enumerate() {
        let fold = i == 1 || i == 2;
        // A fold has two outer bleeds. Do not trim the centre twice.
        let expected = if fold {
            2. * (width - 3. * 72. / 25.4)
        } else {
            width
        };
        let xml = Xml::parse(svg)?;
        let root = xml.root_element();
        assert_eq!(root.attribute("data-font"), Some(font));
        let actual: f64 = root
            .attribute("width")
            .unwrap()
            .trim_end_matches("pt")
            .parse()?;
        assert!((actual - expected).abs() < 0.001);
        assert!(svg.contains(accent));
        let sheet = pdf.get_dictionary(ids[&(i as u32 + 1)])?;
        let bounds = sheet.get(b"MediaBox")?.as_array()?;
        assert!((bounds[2].as_float()? as f64 - expected).abs() < 0.001);
        assert_eq!(bounds[3].as_float()?, 360.);
        let resources = pdf.get_dict_in_dict(sheet, b"Resources")?;
        assert!(
            pdf.get_dict_in_dict(resources, b"XObject")?.is_empty(),
            "plate was rasterised"
        );
        if fold {
            assert!(resources.has(b"ExtGState"));
        }
    }
    let article = edition.article();
    assert!(edition.html.contains("<title>TIDE</title>"));
    assert!(article.descendants().any(|node| node.has_tag_name("h1")));
    let headings: Vec<_> = article
        .descendants()
        .filter_map(|n| n.is_text().then(|| n.text()).flatten())
        .filter(|s| {
            matches!(
                *s,
                "TIDE" | "Crests meet" | "Heights cancel" | "Try tracing paper"
            )
        })
        .collect();
    assert_eq!(
        headings,
        ["TIDE", "Crests meet", "Heights cancel", "Try tracing paper"]
    );
    assert!(
        edition
            .html
            .contains("A crest aligns with a trough of equal depth")
    );
    Ok(())
}

#[test]
fn design_changes_type_palette_and_both_sheet_widths() -> Result<()> {
    let dir = Copy::new("design")?;
    let mut editor = Session::with_source_map();
    let source = dir.read("main.notum")?;
    let original = build(&dir, &mut editor, &source, Template::Article)?;
    check_foldouts(&original, 288., "pagella", "#fd7046")?;
    let edit = source
        .replace("sheet = 101.6", "sheet = 107.95")
        .replace("pagella", "latin-modern")
        .replace("#FD7046", "#E86528");
    let changed = build(&dir, &mut editor, &edit, Template::Article)?;
    check_foldouts(&changed, 306., "latin-modern", "#e86528")?;
    reject(
        &dir,
        &mut editor,
        &edit.replace("sheet = 107.95", "sheet = 5"),
        &changed,
    )?;
    build(&dir, &mut editor, &edit, Template::Article)?.same_as(&changed)?;
    build(&dir, &mut editor, &source, Template::Article)?.same_as(&original)
}
