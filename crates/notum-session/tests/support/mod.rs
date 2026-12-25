//! Revisions shared by the regression suite and the editor benchmark.
pub const SOURCE: &str = include_str!("../../../../examples/kitchen-sync.notum");

pub fn local_edit() -> String {
    let anchor = "together for the table.";
    assert_eq!(SOURCE.matches(anchor).count(), 1);
    SOURCE.replacen(anchor, "together for the party.", 1)
}

pub fn cascading_edit() -> String {
    // A new opening page can be separated from the full article by a page
    // break. Revise the lead as well so the displayed page must be repainted.
    let anchor = "A risotto";
    assert_eq!(SOURCE.matches(anchor).count(), 1);
    let inserted = "Order in the kitchen. ".repeat(650);
    SOURCE.replacen("A good line", "A fine line", 1).replacen(
        anchor,
        &format!("{inserted}{anchor}"),
        1,
    )
}
