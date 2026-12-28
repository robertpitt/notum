//! Snapshot shared manuscript inputs before any output-specific layout.
use super::*;
use notum_graphs::Graph;

/// No filesystem handles survive preparation. A new revision reloads its
/// dependencies, so an editor never accidentally reuses a previous file.
#[derive(Default)]
pub struct Resources {
    pub fonts: notum_assets::ProjectFonts,
    pub references: citations::References,
    pub tables: notum_charts::Tables,
    external_bibliography: Option<String>,
    images: BTreeMap<String, notum_assets::Figure>,
    graphs: BTreeMap<String, Graph>,
}

impl Resources {
    pub fn load(paper: &Paper, dir: &Path) -> Result<Self> {
        let mut inputs = Self {
            fonts: notum_assets::ProjectFonts::load(dir, &paper.font, &paper.math_font)?,
            ..Self::default()
        };
        let bib = match &paper.sources {
            Some(Sources::File(name)) => {
                inputs.external_bibliography = Some(notum_assets::bibliography(dir, name)?);
                inputs.external_bibliography.as_deref()
            }
            Some(Sources::Inline(raw)) => Some(raw.as_str()),
            None => None,
        };
        if let Some(bib) = bib {
            inputs.references = citations::resolve(&paper.blocks, bib, paper.style.trim())?;
        }
        // Bound retained decoded pixels across all distinct images in a revision.
        let mut remaining = 32 << 20;
        for block in &paper.blocks {
            inputs
                .load_block(block, dir, &mut remaining)
                .map_err(|err| format!("line {}: {err}", block.line.unwrap_or(1)))?;
        }
        Ok(inputs)
    }

    fn load_block(&mut self, b: &Block, dir: &Path, remaining: &mut usize) -> Result<()> {
        if let Some((name, _)) = &b.image
            && !self.images.contains_key(name)
        {
            self.images.insert(
                name.clone(),
                notum_assets::figure_with_budget(dir, name, remaining)?,
            );
        }
        if let Some(spec) = &b.chart {
            self.tables.load(&spec.data, dir)?;
        }
        if let Some(graph) = &b.graph
            && let Some((data, ..)) = &graph.data
        {
            self.tables.load(data, dir)?;
            self.graphs.insert(
                b.id.clone(),
                notum_graphs::resolve_with(graph, &self.tables)?,
            );
        }
        Ok(())
    }

    /// Original validated external bibliography from this preparation, if any.
    /// Inline sources already belong to the logical paper.
    pub fn external_bibliography(&self) -> Option<&str> {
        self.external_bibliography.as_deref()
    }

    pub fn image(&self, name: &str) -> Result<&notum_assets::Figure> {
        self.images
            .get(name)
            .ok_or_else(|| "figure was not prepared".into())
    }

    pub(super) fn graph<'a>(&'a self, b: &'a Block) -> Option<&'a Graph> {
        self.graphs.get(&b.id).or(b.graph.as_ref())
    }
}

/// Keep the logical paper and its resolved dependencies together. Borrow for
/// semantic exports, then consume the same revision for fixed pages.
pub struct Prepared {
    pub(super) paper: Paper,
    pub(super) resources: Resources,
}

impl Prepared {
    pub fn new(paper: Paper, assets: &Path) -> Result<Self> {
        let resources = Resources::load(&paper, assets)?;
        Ok(Self { paper, resources })
    }

    pub fn article(&self) -> (&Paper, &Resources) {
        (&self.paper, &self.resources)
    }

    /// Consume the logical input after any reflowable export. Check and
    /// print-only builds return an empty SVG vector.
    pub fn typeset(self, faces: &Path, output: Output) -> Result<(Vec<String>, Report)> {
        let mut report = Report::default();
        let pages = compose_pages(
            self.article(),
            faces,
            Options {
                report: Some(&mut report),
                output,
                ..Default::default()
            },
            write_page,
        )?;
        Ok((pages, report))
    }
}
