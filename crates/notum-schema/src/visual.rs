//! The same vocabulary drives compiler style checking and completion.
use crate::{ArgumentSpec, CommandSpec, Context, catalog, command, lookup};

macro_rules! palette {
    ($($color:literal),* $(,)?) => {
        /// Opaque colours supported by text, tables, diagrams and chart marks.
        pub const PALETTE: &[&str] = &[$($color),*];
        pub(super) const INKS: &[&str] = &[$($color),*, "none"];
    };
}
palette![
    "ink",
    "gray",
    "teal",
    "blue",
    "orange",
    "gold",
    "purple",
    "red",
    "white",
    "black",
    "light-ink",
    "light-gray",
    "light-teal",
    "light-blue",
    "light-orange",
    "light-gold",
    "light-purple",
    "light-red",
    "light-white",
    "light-black",
];

/// Names used in the outer level of a theme.
pub const THEME_ROLES: &[&str] = &[
    "page",
    "title",
    "author",
    "byline",
    "abstract",
    "chapter",
    "appendix",
    "section",
    "subsection",
    "subsubsection",
    "paragraph",
    "code",
    "theorem",
    "equation",
    "table",
    "figure",
    "chart",
    "plot",
    "graph",
    "draw",
    "columns",
    "row",
    "grid",
    "panel",
];

/// Nested role paths use a dot between a command and its child.
pub fn theme_role(path: &str) -> Option<&'static CommandSpec> {
    match path {
        "byline" => command("author"),
        "graph.edge" => Some(&catalog::EDGE),
        "table.header" => Some(&catalog::HEADER),
        "table.cell" => Some(&catalog::CELL),
        _ if THEME_ROLES.contains(&path) => command(path),
        _ => {
            let (outer, child) = path.split_once('.')?;
            if child == "with" {
                return None;
            }
            let context = match outer {
                "graph" if child == "node" => Context::Graph,
                "draw" => Context::Draw,
                "plot" => Context::Plot,
                "chart" => Context::Chart,
                _ => return None,
            };
            lookup(context, child).filter(|spec| spec.option("style").is_some())
        }
    }
}

/// Borrow the validation rule for an unqualified visual property. A target
/// must also expose this property and accept the value in its own domain.
pub fn visual_field(name: &str) -> Option<&'static ArgumentSpec> {
    if matches!(
        name,
        "id" | "source"
            | "data"
            | "style"
            | "caption"
            | "note"
            | "alt"
            | "template"
            | "master"
            | "escaped"
            | "rich"
            | "level"
            | "type"
            | "name"
            | "label"
            | "text"
            | "x"
            | "y"
            | "field"
            | "kind"
            | "from"
            | "to"
            | "domain"
            | "range"
            | "paper"
            | "path"
            | "tab"
            | "side_note"
            | "numbering"
            | "counter"
            | "tag"
            | "title"
            | "footer"
            | "language"
            | "corresponding"
    ) || crate::values::metadata(name)
    {
        return None;
    }
    command("with").and_then(|s| s.option(name)).or_else(|| {
        THEME_ROLES
            .iter()
            .filter_map(|r| command(r))
            .find_map(|s| s.option(name).filter(|a| a.position.is_none()))
    })
}

pub fn is_visual_property(name: &str) -> bool {
    visual_field(name).is_some()
}

impl ArgumentSpec {
    /// Theme roles accept named visual defaults and the page's paper size.
    /// Paper stays out of general-purpose visual styles and `@with`.
    pub fn is_theme_property(&self) -> bool {
        self.name == "paper" || (self.position.is_none() && is_visual_property(self.name))
    }
}
