use std::fmt::Write;
// One vocabulary for parsing and emitting MathML, with exhaustive matches
// in both directions and no runtime lookup table.
macro_rules! mathml_elements {
    ($($kind:ident => $name:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Kind { $($kind),+ }

        impl Kind {
            pub fn from_name(name: &str) -> Result<Self, String> {
                match name {
                    $($name => Ok(Self::$kind),)+
                    _ => Err(format!("unsupported math element {name}")),
                }
            }

            pub fn name(self) -> &'static str {
                match self { $(Self::$kind => $name),+ }
            }
        }
    };
}

mathml_elements! {
    Math => "math",
    Row => "mrow",
    Number => "mn",
    Identifier => "mi",
    Operator => "mo",
    Text => "mtext",
    Space => "mspace",
    Fraction => "mfrac",
    SquareRoot => "msqrt",
    Root => "mroot",
    Superscript => "msup",
    Subscript => "msub",
    SubSup => "msubsup",
    Under => "munder",
    Over => "mover",
    UnderOver => "munderover",
    Style => "mstyle",
    Table => "mtable",
    TableRow => "mtr",
    Cell => "mtd",
    Enclosure => "menclose",
    Padded => "mpadded",
    MultiScripts => "mmultiscripts",
    PreScripts => "mprescripts",
    Empty => "none",
}

/// Immutable parsed expression and its canonical export. The document can
/// forward this tree to layout without parsing the export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tree {
    root: Element,
    xml: String,
}
impl Tree {
    pub fn root(&self) -> &Element {
        &self.root
    }
    pub fn mathml(&self) -> &str {
        &self.xml
    }
    pub fn into_mathml(self) -> String {
        self.xml
    }
}
impl std::ops::Deref for Tree {
    type Target = str;
    fn deref(&self) -> &str {
        self.mathml()
    }
}
impl std::fmt::Display for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.mathml())
    }
}

/// Environments with distinct authoring conventions but the same presentation
/// grid. This hint stays out of the canonical MathML used by layout and HTML.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathEnvironment {
    Gathered,
    Split,
    AlignedAt(u8),
    SmallMatrix,
    Multlined,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub kind: Kind,
    pub environment: Option<MathEnvironment>,
    pub id: String,
    pub attributes: Vec<(String, String)>,
    pub value: Option<String>,
    pub children: Vec<Element>,
}
impl Element {
    pub fn attribute(&self, key: &str) -> Option<&str> {
        if key == "id" {
            return Some(&self.id);
        }
        self.attributes
            .iter()
            .find(|a| a.0 == key)
            .map(|a| a.1.as_str())
    }
    pub fn text(&self) -> Option<&str> {
        self.value.as_deref()
    }
    pub fn has_tag_name(&self, name: &str) -> bool {
        self.kind.name() == name
    }
    pub fn first_element_child(&self) -> Option<&Element> {
        self.children.first()
    }
    fn write(&self, out: &mut String) {
        let tag = self.kind.name();
        write!(out, "<{tag}").unwrap();
        if self.kind == Kind::Math {
            out.push_str(r#" xmlns="http://www.w3.org/1998/Math/MathML""#)
        }
        write!(out, r#" id="{}""#, self.id).unwrap();
        for (k, v) in &self.attributes {
            write!(out, r#" {k}=""#).unwrap();
            escape(v, out, true);
            out.push('"');
        }
        out.push('>');
        if let Some(value) = &self.value {
            escape(value, out, false)
        }
        for child in &self.children {
            child.write(out)
        }
        write!(out, "</{tag}>").unwrap();
    }
}
fn escape(value: &str, out: &mut String, attr: bool) {
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
}

// Only parser-owned attribute constants and validated numeric lists enter here.
fn attributes(mut input: &str) -> Vec<(String, String)> {
    let mut result = vec![];
    while let Some((key, rest)) = input.trim_start().split_once("=\"") {
        let (value, tail) = rest.split_once('"').expect("closed static attribute");
        result.push((key.into(), value.into()));
        input = tail;
    }
    result
}

/// Marks are offsets into completed siblings. Unwrapped token text occupies
/// one pending slot until it is promoted to a leaf.
#[derive(Default)]
pub(super) struct Buffer {
    nodes: Vec<Element>,
    pending: String,
}
impl Buffer {
    pub fn len(&self) -> usize {
        self.nodes.len() + usize::from(!self.pending.is_empty())
    }
    pub fn push(&mut self, c: char) {
        self.pending.push(c)
    }
    pub fn push_str(&mut self, text: &str) {
        self.pending.push_str(text)
    }
    pub fn blank(&self, start: usize) -> bool {
        self.nodes.len() == start && self.pending.trim().is_empty()
    }
    pub fn truncate(&mut self, start: usize) {
        self.pending.clear();
        self.nodes.truncate(start)
    }
    pub fn split_off(&mut self, start: usize) -> Vec<Element> {
        self.nodes.split_off(start)
    }
    pub fn extend(&mut self, nodes: Vec<Element>) {
        self.nodes.extend(nodes)
    }
    pub fn wrap(&mut self, tag: &str, start: usize, attrs: &str, id: String) {
        let kind = Kind::from_name(tag).expect("registered parser element");
        let children = if start == self.nodes.len() {
            vec![]
        } else {
            self.nodes.split_off(start)
        };
        let value = (!self.pending.is_empty()).then(|| std::mem::take(&mut self.pending));
        self.nodes.push(Element {
            kind,
            environment: None,
            id,
            attributes: attributes(attrs),
            value,
            children,
        })
    }
    pub fn mark_table(&mut self, index: usize, environment: MathEnvironment) {
        debug_assert_eq!(self.nodes[index].kind, Kind::Table);
        self.nodes[index].environment = Some(environment);
    }
    pub fn force_limits(&mut self, start: usize) {
        for node in &mut self.nodes[start..] {
            for (key, value) in &mut node.attributes {
                if key == "movablelimits" {
                    *value = "false".into()
                }
            }
        }
    }
    /// A styled operator is still one token. Preserve its alphabet while
    /// applying the same prefix spacing as an ordinary operator name.
    pub fn style_operator(&mut self, start: usize) -> Result<(), String> {
        let token = &mut self.nodes[start];
        if token.kind != Kind::Identifier {
            return Err("expected an identifier as a styled operator name".into());
        }
        token.kind = Kind::Operator;
        token.attributes.extend(attributes(
            r#" form="prefix" lspace="0em" rspace="0.166667em""#,
        ));
        Ok(())
    }
    pub fn finish(
        self,
        id: &str,
        mode: &str,
        tag: Option<(String, bool)>,
        unnumbered: bool,
    ) -> Tree {
        let mut attrs = attributes(mode);
        if let Some((tag, star)) = tag {
            attrs.push(("data-tag".into(), tag));
            if star {
                attrs.push(("data-tag-star".into(), "true".into()))
            }
        }
        if unnumbered {
            attrs.push(("data-unnumbered".into(), "true".into()))
        }
        let root = Element {
            kind: Kind::Math,
            environment: None,
            id: id.to_owned(),
            attributes: attrs,
            value: None,
            children: self.nodes,
        };
        let mut xml = String::new();
        root.write(&mut xml);
        Tree { root, xml }
    }
}
