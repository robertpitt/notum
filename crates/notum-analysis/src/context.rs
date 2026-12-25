use notum_schema::Context;

/// Select the vocabulary at a command's start. The parent name excludes
/// the leading @. In a container that permits both prose and blocks, pass
/// true for a block boundary and false for a command within a paragraph.
pub fn context(parent: Option<&str>, block: bool) -> Context {
    match parent {
        Some("grid") => Context::Grid,
        Some("row") => Context::Row,
        Some("panel") => Context::Panel,
        Some("table") => Context::Table,
        Some("graph") => Context::Graph,
        Some("group") => Context::Group,
        Some("draw") => Context::Draw,
        Some("plot") => Context::Plot,
        Some("chart") => Context::Chart,
        Some("math") => Context::Math,
        Some("columns" | "with" | "if" | "else" | "for" | "define") if block => Context::Body,
        Some("box" | "subfigure" | "region" | "cell") if block => Context::Box,
        None if block => Context::Document,
        _ => Context::Inline,
    }
}
