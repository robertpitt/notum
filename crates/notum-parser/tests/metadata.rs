use notum_parser::parse_spanned;

#[test]
fn academic_fields_are_separate_from_the_visible_byline() {
    let src = r#"@title(keywords: "algorithms, data", date: "October", location: "Oxford", conference: "Science", doi: "10.1234/example", isbn: "978-0-00-000000-0") { Research }
@author(affiliation: " Institute ", department: "Systems", city: "York", country: "UK", email: "a_b@example.org", orcid: "0000-0002-1825-0097", corresponding: true) { **First** Author }
@author { Second Author }
# Results
Data."#;
    let parsed = parse_spanned(src).unwrap();
    let paper = parsed.paper;
    assert_eq!(paper.publication.doi.as_deref(), Some("10.1234/example"));
    assert_eq!(
        paper.publication.keywords.as_deref(),
        Some("algorithms, data")
    );
    assert_eq!(paper.blocks[0].text, "Research");
    let b = &paper.blocks[1];
    assert_eq!(b.text, "First Author");
    assert_eq!(&src[b.inlines[0].span.clone()], "**First**");
    let author = b.author.as_ref().unwrap();
    assert_eq!(author.affiliation.as_deref(), Some("Institute"));
    assert_eq!(author.email.as_deref(), Some("a_b@example.org"));
    assert!(author.corresponding);
    assert!(paper.blocks[2].author.is_none());
}

#[test]
fn rejects_invalid_metadata_at_the_command() {
    for (command, field) in [
        ("author", r#"email: "first@second@third""#),
        ("author", r#"orcid: "0000-0002-1825-0098""#),
        ("author", r#"department: "    ""#),
        ("author", r#"corresponding: maybe"#),
        ("title", r#"keywords: "a, , b""#),
        ("title", r#"doi: "invalid""#),
    ] {
        let src = format!("// Initial\n@{command}({field}) {{ Text }}\nBody.");
        let error = parse_spanned(&src).unwrap_err();
        assert_eq!(error.line, 2, "{src}");
        assert!(
            error.message.contains(field.split_once(':').unwrap().0),
            "{error}"
        );
    }
}
