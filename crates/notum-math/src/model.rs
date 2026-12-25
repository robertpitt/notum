//! Typed projection of the numbered Presentation MathML tree. Source positions
//! are UTF-8 byte ranges in the expression supplied to parse.
use super::Result;
use notum_math_syntax::Element;
pub use notum_math_syntax::Kind;
use std::{collections::HashMap, ops::Range};

#[derive(Debug, Clone)]
pub struct Expression {
    pub kind: Kind,
    pub id: String,
    pub span: Range<usize>,
    pub value: Option<String>,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Expression>,
}

impl Expression {
    /// Generated wrappers without their own token cover the union of their children.
    pub fn parse(body: &str, number: usize) -> Result<Self> {
        if body.len() > 65536 {
            return Err("equation exceeds 64 KiB".into());
        }
        let (tree, map) = notum_math_syntax::mapped_tree(body, number)?;
        let spans = map.into_iter().collect();

        Self::read(tree.root(), &spans, 0..body.len())
    }
    /// Map a replacement's complete subtree to its outermost authored call.
    pub fn parse_with(body: &str, number: usize, definitions: &super::Definitions) -> Result<Self> {
        let mapped = definitions.expand_mapped(body)?;
        let mut root = Self::parse(&mapped.text, number)?;
        fn restore(node: &mut Expression, mapped: &notum_math_expand::Mapped) {
            node.span = mapped.original_span(node.span.clone());
            for child in &mut node.children {
                restore(child, mapped)
            }
        }
        restore(&mut root, &mapped);
        Ok(root)
    }

    fn read(
        node: &Element,
        spans: &HashMap<usize, Range<usize>>,
        outer: Range<usize>,
    ) -> Result<Self> {
        let kind = node.kind;
        let id = node.attribute("id").ok_or("missing node ID")?.to_string();
        let serial = if kind == Kind::Math {
            0
        } else {
            id.rsplit('-').next().unwrap().parse()?
        };
        let exact = spans.get(&serial);
        let inherited = exact.unwrap_or(&outer);
        let children = node
            .children
            .iter()
            .map(|n| Self::read(n, spans, inherited.clone()))
            .collect::<Result<Vec<_>>>()?;
        let span = exact.cloned().unwrap_or_else(|| {
            let mut ranges = children.iter().map(|child| child.span.clone());
            ranges
                .next()
                .map(|first| ranges.fold(first, |a, b| a.start.min(b.start)..a.end.max(b.end)))
                .unwrap_or(outer)
        });
        Ok(Self {
            kind,
            id,
            span,
            value: node.text().map(str::to_string),
            attributes: node.attributes.clone(),
            children,
        })
    }
}
