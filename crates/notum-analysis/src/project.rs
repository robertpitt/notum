//! Project analysis keeps one syntax tree per file and a source map for the
//! expanded manuscript used by the strict parser. All paths use the root dir.
use super::{Analysis, symbols};
use notum_assets::MAX_SOURCE;
use notum_diagnostics::{Diagnostic, FileId, Span};
use notum_syntax::{Command, Mode, Tree};
use std::{
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
};

/// Analyze an in-memory root revision and its local text dependencies.
pub fn analyze_project(source: &str, dir: &Path) -> Analysis {
    inspect_root(
        &notum_document::Revision::new(source.into(), notum_assets::SourceKind::Notum),
        dir,
    )
}

pub(super) fn inspect_root(shared: &notum_document::Revision, dir: &Path) -> Analysis {
    let source = shared.source();
    let mut result = Analysis::default();
    let root = result.files.add("main.notum", source);
    if source.len() > MAX_SOURCE {
        result.trees.push(Default::default());
        result.diagnostics.push(Diagnostic::error(
            "F0603",
            root,
            0..0,
            "manuscript exceeds 16 MiB",
        ));
        return result;
    }
    // Reserve file zero while the revision owns its tree. Expansion can
    // borrow that tree unless includes produce a different manuscript.
    let revision = shared.native().unwrap();
    result.trees.push(Default::default());
    let mut project = Project {
        dir,
        result,
        loaded: HashMap::new(),
        stack: Vec::new(),
        pieces: Vec::new(),
        expanded_len: source.len(),
        work: source.len(),
        includes: 0,
        dependencies: 0,
        loaded_bytes: 0,
    };
    project.visit(root, source.len(), revision.tree());
    let program = project
        .pieces
        .iter()
        .any(|p| notum_parser::uses_program(project.result.files.slice(p).unwrap()));
    let expansion = (program && project.includes == 0 && project.result.diagnostics.is_empty())
        .then(|| revision.shared_expansion());
    project.result.trees[root.0] = revision.syntax().tree().clone();
    if program {
        if project.result.diagnostics.is_empty() {
            let mut result = std::mem::take(&mut project.result);
            if let Some(expansion) = expansion {
                result.program(source, expansion, shared.parse().is_ok(), |range| {
                    root.span(range)
                });
            } else {
                let text: String = project
                    .pieces
                    .iter()
                    .map(|p| result.files.slice(p).unwrap())
                    .collect();
                result.program(
                    &text,
                    notum_program::expand(&text).map(std::sync::Arc::new),
                    false,
                    |range| project.origin(range),
                );
            }
            return result;
        }
        return project.result;
    }
    project.result.finish();
    if !project
        .result
        .diagnostics
        .iter()
        .any(|d| d.code.starts_with("F06"))
    {
        project.strict(shared);
    }
    symbols::link_math(&mut project.result);
    project.result
}

struct Project<'a> {
    dir: &'a Path,
    result: Analysis,
    loaded: HashMap<PathBuf, FileId>,
    stack: Vec<FileId>,
    pieces: Vec<Span>,
    expanded_len: usize,
    work: usize,
    includes: usize,
    dependencies: usize,
    loaded_bytes: usize,
}

enum Kind {
    Include,
    Bibliography,
    Csv(String),
}

struct Dependency {
    name: String,
    kind: Kind,
    value: Range<usize>,
    replace: Range<usize>,
}

fn dependency(source: &str, cmd: &Command) -> Result<Option<Dependency>, &'static str> {
    let name = &source[cmd.name.clone()];
    let path_arg = cmd
        .args
        .first()
        .filter(|a| a.name.as_ref().is_none_or(|n| &source[n.clone()] == "path"));
    let (arg, kind) = match name {
        "include" => (path_arg, Kind::Include),
        "sources" => (path_arg, Kind::Bibliography),
        "data" => {
            let named = |key: &str| {
                cmd.args
                    .iter()
                    .find(|a| a.name.as_ref().is_some_and(|k| &source[k.clone()] == key))
            };
            let Some(dataset) = named("id") else {
                return Ok(None);
            };
            (
                named("source"),
                Kind::Csv(source[dataset.value.clone()].into()),
            )
        }
        _ => return Ok(None),
    };
    let mut replace = cmd.span.clone();
    let path = arg
        .and_then(|a| source[a.value.clone()].strip_prefix('"')?.strip_suffix('"'))
        .filter(|s| !s.is_empty() && !s.contains('"'));
    if name == "include" {
        let before = source[..cmd.span.start].rsplit('\n').next().unwrap();
        let after = source[cmd.span.end..].split('\n').next().unwrap();
        if !before.trim().is_empty()
            || !after.trim().is_empty()
            || cmd.body.is_some()
            || source[cmd.span.clone()].contains('\n')
            || cmd.args.len() != 1
            || path.is_none()
            || !source[cmd.span.clone()].ends_with(')')
        {
            return Err("expected @include(\"chapter.notum\") on its own line");
        }
        replace.end += after.len();
    }
    Ok(path.zip(arg).map(|(name, arg)| Dependency {
        name: name.into(),
        kind,
        value: arg.value.clone(),
        replace,
    }))
}

impl Project<'_> {
    fn visit(&mut self, id: FileId, len: usize, tree: &Tree) {
        let mut start = 0;
        for cmd in &tree.commands {
            if self.result.diagnostics.len() >= 128 {
                break;
            }
            let source = self.result.files.source(id).unwrap();
            if !matches!(&source[cmd.name.clone()], "data" | "sources" | "include")
                || !tree
                    .token_at(cmd.span.start)
                    .is_some_and(|token| token.mode == Mode::Document)
            {
                continue;
            }
            if &source[cmd.name.clone()] == "include"
                && let Err(msg) = notum_parser::check_include(source, tree, cmd)
            {
                self.result
                    .diagnostics
                    .push(Diagnostic::error("F0601", id, cmd.span.clone(), msg));
                continue;
            }
            let dep = match dependency(source, cmd) {
                Ok(Some(dep)) => dep,
                Ok(None) => continue,
                Err(message) => {
                    self.result.diagnostics.push(Diagnostic::error(
                        "F0601",
                        id,
                        cmd.span.clone(),
                        message,
                    ));
                    continue;
                }
            };
            self.dependencies += 1;
            if self.dependencies > 256 {
                self.result.diagnostics.push(Diagnostic::error(
                    "F0603",
                    id,
                    dep.value,
                    "project dependency limit exceeded",
                ));
                break;
            }
            match self.load(&dep) {
                Err((code, message)) => self
                    .result
                    .diagnostics
                    .push(Diagnostic::error(code, id, dep.value, message)),
                Ok(child) if matches!(dep.kind, Kind::Include) => {
                    let child_len = self
                        .result
                        .files
                        .source(child)
                        .unwrap()
                        .trim_end_matches(['\r', '\n'])
                        .len();
                    let replaced = dep.replace.end.min(len) - dep.replace.start;
                    let next = self.expanded_len - replaced + child_len;
                    self.work += next;
                    if next > MAX_SOURCE || self.work > 256 << 20 {
                        self.result.diagnostics.push(Diagnostic::error(
                            "F0603",
                            id,
                            dep.value,
                            "include expansion limit exceeded",
                        ));
                        break;
                    }
                    self.expanded_len = next;
                    self.pieces.push(id.span(start..dep.replace.start));
                    self.stack.push(child);
                    let child_tree = std::mem::take(&mut self.result.trees[child.0]);
                    self.visit(child, child_len, &child_tree);
                    self.result.trees[child.0] = child_tree;
                    self.stack.pop();
                    start = dep.replace.end.min(len);
                }
                Ok(_) => {}
            }
        }
        self.pieces.push(id.span(start..len));
    }

    fn load(&mut self, dep: &Dependency) -> Result<FileId, (&'static str, String)> {
        let name = dep.name.as_str();
        if matches!(dep.kind, Kind::Include) {
            self.includes += 1;
            if self.stack.len() >= 16 || self.includes > 128 {
                return Err((
                    "F0603",
                    "include limit exceeded (16 levels, 128 files)".into(),
                ));
            }
        }
        let id = if let Some(&id) = self.loaded.get(Path::new(name)) {
            let extension = match dep.kind {
                Kind::Include => ".notum",
                Kind::Bibliography => ".bib",
                Kind::Csv(_) => ".csv",
            };
            if !name.ends_with(extension) {
                return Err(("F0601", format!("expected a {extension} file")));
            }
            if self.stack.contains(&id) {
                return Err(("F0602", format!("include cycle at {name}")));
            }
            id
        } else {
            let text = match dep.kind {
                Kind::Include => notum_assets::fragment(self.dir, name),
                Kind::Bibliography => notum_assets::bibliography(self.dir, name),
                Kind::Csv(_) => notum_assets::csv(self.dir, name)
                    .and_then(|bytes| String::from_utf8(bytes).map_err(Into::into)),
            }
            .map_err(|error| ("F0601", format!("could not read {name}: {error}")))?;
            self.loaded_bytes += text.len();
            if self.loaded_bytes > 32 << 20 {
                return Err(("F0603", "project text dependencies exceed 32 MiB".into()));
            }
            let id = self.result.files.add(name, text);
            self.loaded.insert(name.into(), id);
            let text = self.result.files.source(id).unwrap();
            let tree = if matches!(dep.kind, Kind::Include) {
                notum_syntax::parse(id, text)
            } else {
                if matches!(dep.kind, Kind::Bibliography) {
                    symbols::bib(
                        &mut self.result.symbols,
                        id,
                        text,
                        0,
                        &mut self.result.diagnostics,
                    );
                }
                Tree::default()
            };
            self.result.trees.push(tree.into());
            id
        };
        if let Kind::Csv(owner) = &dep.kind {
            symbols::csv(
                &mut self.result.symbols,
                id,
                self.result.files.source(id).unwrap(),
                owner,
            );
        }
        Ok(id)
    }

    // A declaration in a fragment can remain visible past its final byte.
    // Intersect its expanded lexical scope with each original source piece.
    fn notation(&mut self, flat: &Tree, source: &str) {
        use crate::SymbolKind;
        let mut base = 0;
        let pieces: Vec<_> = self
            .pieces
            .iter()
            .map(|piece| {
                let start = base;
                base += piece.range.len();
                (start..base, piece)
            })
            .collect();
        let mut imported = Vec::new();
        for symbol in self
            .result
            .symbols
            .iter()
            .filter(|s| s.kind == SymbolKind::Math)
        {
            for (bytes, piece) in &pieces {
                if symbol.span.file != piece.file || !piece.range.contains(&symbol.span.range.start)
                {
                    continue;
                }
                let offset = bytes.start + (symbol.span.range.start - piece.range.start);
                let Some(mut block) = flat.command_at(offset) else {
                    continue;
                };
                // @define and @use have a parent @math. A TeX
                // declaration is a direct token sequence in @math.
                if let Some(i) = block.parent
                    && &source[flat.commands[i].name.clone()] == "math"
                {
                    block = &flat.commands[i];
                }
                let end = block
                    .parent
                    .and_then(|p| flat.commands[p].body.as_ref())
                    .map_or(base, |r| r.end);
                for (part, other) in &pieces {
                    if part.end < block.span.end || part.start > end || other.file == piece.file {
                        continue;
                    }
                    let local =
                        |n: usize| other.range.start + (n.clamp(part.start, part.end) - part.start);
                    let mut copy = symbol.clone();
                    copy.scope = Some(other.file.span(local(block.span.end)..local(end)));
                    imported.push(copy);
                    if imported.len() > 65536 {
                        self.result.diagnostics.push(Diagnostic::error(
                            "F0603",
                            piece.file,
                            symbol.span.range.clone(),
                            "too many cross-file notation bindings",
                        ));
                        return;
                    }
                }
            }
        }
        self.result.symbols.extend(imported);
    }

    fn strict(&mut self, shared: &notum_document::Revision) {
        let source = shared.source();
        let mut expanded = String::new();
        let manuscript = if self.includes == 0 {
            source
        } else {
            expanded.reserve(self.expanded_len);
            for piece in &self.pieces {
                expanded.push_str(self.result.files.slice(piece).unwrap());
            }
            &expanded
        };
        // The unmerged root was already checked for program syntax. Joins
        // between files can introduce syntax that no single piece contains.
        let error = if self.includes == 0 {
            shared.parse().as_ref().err().cloned()
        } else {
            notum_parser::parse_spanned(manuscript).err()
        };
        let flat = (self.includes > 0
            && (error.is_some()
                || self
                    .result
                    .symbols
                    .iter()
                    .any(|s| s.kind == crate::SymbolKind::Math)))
        .then(|| notum_syntax::parse(FileId(0), manuscript));
        if let Some(tree) = &flat {
            self.notation(tree, manuscript);
        }
        if let Some(error) = error {
            let mut formulas = Vec::new();
            super::math::recover(
                FileId(0),
                manuscript,
                flat.as_ref().unwrap_or(&self.result.trees[0]),
                &mut formulas,
            );
            for mut d in formulas {
                if self.result.diagnostics.len() >= 128 {
                    break;
                }
                d.primary = self.origin(d.primary.range);
                for fix in &mut d.fixes {
                    fix.span = self.origin(fix.span.range.clone());
                }
                self.result.diagnostics.push(d);
            }
            let span = self.origin(error.span);
            self.result
                .strict_error(span.file, span.range, error.message);
        }
    }

    /// Map a range in the virtual manuscript to its original revision. A
    /// crossing diagnostic can only select the portion in the first file.
    fn origin(&self, range: Range<usize>) -> Span {
        let mut base = 0;
        for piece in &self.pieces {
            let end = base + piece.range.len();
            if range.start < end || end == self.expanded_len {
                let local = |offset: usize| piece.range.start + (offset.min(end) - base);
                return piece.file.span(local(range.start)..local(range.end));
            }
            base = end;
        }
        unreachable!("expanded spans are covered by the source pieces")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SymbolKind;
    use std::fs;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new(name: &str) -> Self {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target")
                .join(format!("project-{name}-{}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn write(&self, name: &str, text: &str) {
            fs::write(self.0.join(name), text).unwrap();
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn nested_includes_keep_file_identity_and_strict_error_spans() {
        let dir = Fixture::new("map");
        fs::create_dir(dir.0.join("chapters")).unwrap();
        dir.write(
            "chapters/one.notum",
            "Intro.\r\n@include(\"two.notum\")\r\n",
        );
        dir.write("two.notum", "@section(id: \"sec\") { Heading }\n");
        let root = "🦀 See @ref(\"sec\").\n@include(\"chapters/one.notum\")\n";
        let good = analyze_project(root, &dir.0);
        assert!(good.diagnostics.is_empty(), "{:?}", good.diagnostics);
        assert_eq!(good.files.ids().len(), 3);
        let definition = good
            .definition_at(FileId(0), root.find("sec").unwrap())
            .unwrap();
        assert_eq!(
            good.files.path(definition.file),
            Some(Path::new("two.notum"))
        );
        assert_eq!(good.files.slice(definition), Some("sec"));

        dir.write("two.notum", "É\n@subsection { No preceding section }\n");
        let bad = analyze_project("@include(\"chapters/one.notum\")\n", &dir.0);
        let error = bad.diagnostics.iter().find(|d| d.code == "F0501").unwrap();
        assert_eq!(error.primary.file, FileId(2));
        assert_eq!(bad.files.slice(&error.primary), Some("@subsection"));
    }

    #[test]
    fn external_bibliography_and_dataset_are_indexed_as_text() {
        let dir = Fixture::new("assets");
        dir.write("work.bib", "@book{example,title={Title}}");
        dir.write("numbers.csv", "Year,Count\n2023,1\n");
        let root = "@sources(\"work.bib\")\n@data(id: values, source: \"numbers.csv\")\nText.";
        let result = analyze_project(root, &dir.0);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        for (kind, name, file) in [
            (SymbolKind::Citation, "example", "work.bib"),
            (SymbolKind::Column, "Count", "numbers.csv"),
        ] {
            let symbol = result
                .symbols
                .iter()
                .find(|s| s.kind == kind && s.name == name)
                .unwrap();
            assert_eq!(result.files.path(symbol.span.file), Some(Path::new(file)));
            assert_eq!(result.files.slice(&symbol.span), Some(name));
            if kind == SymbolKind::Column {
                assert_eq!(symbol.owner.as_deref(), Some("values"));
            }
            assert!(result.trees[symbol.span.file.0].commands.is_empty());
        }
    }

    #[test]
    fn markdown_navigation_and_named_includes_respect_opaque_code() {
        let dir = Fixture::new("shortcuts");
        dir.write("notes.notum", "# Café {#cafe}\r\n\r\n- Read\r\n- Eat\r\n");
        dir.write("paper.bib", "@book{example,title={Title}}");
        let root = r#"@sources(path: "paper.bib")
See [#cafe].
@include(path: "notes.notum")
```rust
if x {
@include("unreachable.notum")
@data(id: a, source: "missing.csv")
```
"#;
        let result = analyze_project(root, &dir.0);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.files.ids().len(), 3);
        let dest = result
            .definition_at(FileId(0), root.find("cafe").unwrap())
            .unwrap();
        assert_eq!(result.files.path(dest.file), Some(Path::new("notes.notum")));
        assert_eq!(result.files.slice(dest), Some("cafe"));
        assert!(
            result
                .symbols
                .iter()
                .any(|s| s.kind == SymbolKind::Citation && s.name == "example")
        );
    }

    #[test]
    fn include_at_a_block_boundary_in_columns() {
        let dir = Fixture::new("columns");
        dir.write("part.notum", "@section(id: \"part\") { Chapter }\nText.\n");
        let root = "@columns(2) {\n   @include(\"part.notum\")\n   See @ref(\"part\").\n}";
        let result = analyze_project(root, &dir.0);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.files.ids().len(), 2);
        let span = result
            .definition_at(FileId(0), root.rfind("part").unwrap())
            .unwrap();
        assert_eq!(span.file, FileId(1));
        assert_eq!(result.files.slice(span), Some("part"));
    }

    #[test]
    fn boundaries_cycles_and_literal_commands() {
        let dir = Fixture::new("bounds");
        dir.write("a.notum", "@include(\"a.notum\")");
        let root = "@code {\n@include(\"literal.notum\")\n}\n@include(\"a.notum\")\n@include(\"../unsafe.notum\")";
        let result = analyze_project(root, &dir.0);
        assert_eq!(result.files.ids().len(), 2);
        assert!(
            result.diagnostics.iter().any(|d| d.code == "F0601"
                && result.files.slice(&d.primary) == Some("\"../unsafe.notum\""))
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == "F0602" && d.primary.file == FileId(1))
        );
        dir.write("b.notum", "Valid text.");
        let too_many = analyze_project(&"@include(\"b.notum\")\n".repeat(129), &dir.0);
        assert!(too_many.diagnostics.iter().any(|d| d.code == "F0603"));
    }

    #[test]
    fn notation_follows_the_expanded_lexical_scope() {
        let dir = Fixture::new("notation");
        dir.write(
            "math.notum",
            r#"@math { @define("surface") { S } }
Child $\radius$."#,
        );
        let root = r#"@columns(1) {
@math { @define("radius") { r } }
@include("math.notum")
Use $\surface$.
}"#;
        let a = analyze_project(root, &dir.0);
        assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
        let imported = root.find("surface").unwrap();
        assert!(a.visible(FileId(0), imported).any(|s| s.name == "surface"));
        assert!(
            !a.visible(FileId(0), root.len())
                .any(|s| s.name == "surface")
        );
        assert!(a.visible(FileId(1), 0).any(|s| s.name == "radius"));
        assert_eq!(
            a.definition_at(FileId(0), imported).unwrap().file,
            FileId(1)
        );
    }

    #[test]
    fn included_formula_fixes_use_the_authors_file() {
        let dir = Fixture::new("math-fixes");
        dir.write("part.notum", "𝑎 $\\frca{1}{2} + \\oops$\r\n");
        let a = analyze_project("Intro.\n@include(\"part.notum\")\n$\\other$.", &dir.0);
        assert_eq!(a.diagnostics.len(), 3, "{:?}", a.diagnostics);
        let correction = &a
            .diagnostics
            .iter()
            .find(|d| a.files.slice(&d.primary) == Some(r"\frca"))
            .unwrap()
            .fixes[0];
        assert_eq!(correction.span.file, FileId(1));
        assert_eq!(a.files.slice(&correction.span), Some(r"\frca"));
        assert_eq!(correction.replacement, r"\frac");
        assert!(
            a.diagnostics.iter().any(
                |d| d.primary.file == FileId(0) && a.files.slice(&d.primary) == Some(r"\other")
            )
        );
    }

    #[test]
    fn program_includes_keep_child_symbols_and_errors() {
        let dir = Fixture::new("program-source");
        dir.write(
            "part.notum",
            "@section(id: \"t\") { ${title} }\n@let n = 3\n",
        );
        let src =
            "@let title = \"Café\"\n@include(\"part.notum\")\nSee @ref(\"t\") for ${n} guests.";
        let result = analyze_project(src, &dir.0);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let dest = result
            .definition_at(FileId(0), src.find("\"t\"").unwrap() + 1)
            .unwrap();
        assert_eq!(dest.file, FileId(1));
        assert_eq!(result.files.slice(dest), Some("t"));
        dir.write("part.notum", "@section(id: \"t\") { ${typo} }");
        let result = analyze_project(src, &dir.0);
        assert_eq!(result.diagnostics[0].primary.file, FileId(1));
        assert_eq!(result.diagnostics[0].code, "F0901");
    }
}
