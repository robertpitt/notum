use notum_analysis::{inspect, inspect_revision};
use notum_document::{Revision, SourceKind};
use std::{path::Path, sync::Arc};

#[test]
fn language_services_share_authored_syntax_across_edits() {
    let base = Path::new(".");
    let mut rev = Revision::new("First.\n\nSecond.\n\nLast.".into(), SourceKind::Notum);
    for body in [
        "Café.",
        "@section(id: \"methods\") { Tools }",
        "# Heading",
        "@let count: int = 3\nValue ${count}.",
        "@section { Unfinished",
        "Second.",
    ] {
        rev = rev.revise(format!("First.\n\n{body}\n\nLast."));
        let analysis = inspect_revision(&rev, base, true);
        let clean = inspect(rev.source(), base, rev.kind(), true);
        assert!(Arc::ptr_eq(rev.tree().unwrap(), &analysis.trees[0]));
        assert_eq!(analysis.trees, clean.trees);
        assert_eq!(analysis.symbols, clean.symbols);
        assert_eq!(analysis.references, clean.references);
        assert_eq!(analysis.diagnostics, clean.diagnostics);
    }
}
