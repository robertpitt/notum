//! Document presets. Keep indices stable for the editor's saved shortcuts.

/// Metadata shared by the New menu, command palette and mobile document picker.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Template {
    pub label: &'static str,
    pub filename: &'static str,
    pub source: &'static str,
    /// Select this title when creating an editable document from the template.
    pub placeholder: Option<&'static str>,
    /// Reopening an example may return to an existing copy in the workspace.
    pub example: bool,
}

pub const BLANK: usize = 0;
pub const ARTICLE: usize = 1;
pub const PAPER: usize = 2;
pub const KITCHEN_SYNC: usize = 3;
pub const FOLD: usize = 4;
pub const GRAPHICS: usize = 5;
pub const MARKDOWN: usize = 6;
pub const DOCUMENTATION: usize = 7;

/// Presets are embedded so opening an example never requires a network or file picker.
pub const TEMPLATES: [Template; 8] = [
    Template {
        label: "New blank document",
        filename: "untitled.notum",
        source: "",
        placeholder: None,
        example: false,
    },
    Template {
        label: "New article",
        filename: "article.notum",
        source: notum_ide::authoring::ARTICLE,
        placeholder: Some("Article title"),
        example: false,
    },
    Template {
        label: "New two-column paper",
        filename: "paper.notum",
        source: notum_ide::authoring::PAPER_TEMPLATE,
        placeholder: Some("Research title"),
        example: false,
    },
    Template {
        label: "Kitchen Sync example",
        filename: "kitchen-sync.notum",
        source: include_str!("../../../examples/kitchen-sync.notum"),
        placeholder: None,
        example: true,
    },
    Template {
        label: "Fold example",
        filename: "fold.notum",
        source: include_str!("../../../examples/fold.notum"),
        placeholder: None,
        example: true,
    },
    Template {
        label: "Graphics example",
        filename: "graphics.notum",
        source: include_str!("../../../examples/graphics.notum"),
        placeholder: None,
        example: true,
    },
    Template {
        label: "New Markdown document",
        filename: "untitled.md",
        source: "",
        placeholder: None,
        example: false,
    },
    Template {
        label: "Notum documentation",
        filename: "documentation.notum",
        source: include_str!("../../../docs/documentation.notum"),
        placeholder: None,
        example: true,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_presets_are_named_and_editable() {
        let mut names = std::collections::HashSet::new();
        for template in TEMPLATES {
            assert!(names.insert(template.filename));
            assert!(template.filename.ends_with(".notum") || template.filename.ends_with(".md"));
            if let Some(title) = template.placeholder {
                assert!(template.source.contains(title));
            }
            if template.example {
                assert!(!template.source.is_empty());
            }
        }
        assert!(TEMPLATES[BLANK].source.is_empty());
        assert_eq!(TEMPLATES[MARKDOWN].filename, "untitled.md");
    }
}
