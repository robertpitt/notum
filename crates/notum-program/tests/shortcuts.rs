use notum_diagnostics::FileId;
use notum_program::{expand, recover_labels};

#[test]
fn incomplete_prefixes_recover_only_authored_heading_ids() {
    let sample = "# Café {#main}\r\n@columns(2) {\n## Study {#detail}\n@code {\n# Code {#hidden}\n}\n}\n~~~rust\n# Faux {#hidden}\n~~~\n\n| A | B |\n| :--- | ---: |\n| 2 | 3 |\n\n- [#main] and [link](https://example.org/)\n@let broken = ${";
    for n in sample.char_indices().map(|(i, _)| i).chain([sample.len()]) {
        let prefix = &sample[..n];
        let tree = notum_syntax::parse(FileId(0), prefix);
        let ids = recover_labels(prefix, &tree)
            .into_iter()
            .map(|r| &prefix[r])
            .collect::<Vec<_>>();
        let expected = ["main", "detail"]
            .into_iter()
            .filter(|name| prefix.contains(&format!("{{#{name}}}")))
            .collect::<Vec<_>>();
        assert_eq!(ids, expected, "{prefix}");
        match expand(prefix) {
            Ok(output) => {
                for (i, c) in output.text.char_indices() {
                    let r = output.original_span(i..i + c.len_utf8());
                    assert!(prefix.get(r).is_some(), "{prefix}");
                }
            }
            Err(e) => assert!(prefix.get(e.span).is_some(), "{prefix}"),
        }
    }
}

#[test]
fn shortcut_spelling_cannot_reenter_program_expansion_as_markup() {
    let input = r#"@let example = "[#missing]"
${example}
@data(id: series) {
Name | Number
[#data] | 2
}
@literal { [#literal] }
@code {
- One
# Title {#not_a_label}
}
"#;
    let lowered = expand(input).unwrap();
    assert!(lowered.text.contains("[#missing]"));
    assert!(lowered.text.contains("[#data]"));
    assert!(lowered.text.contains("[#literal]"));
    assert!(!lowered.text.contains("@ref("));
    assert!(!lowered.text.contains("@section"));
}

#[test]
fn test_revision_expansion_maps_across_generated_boundaries()
-> Result<(), Box<dyn std::error::Error>> {
    // -- Setup & Fixtures
    let source = "# Café {#id}\nSee [#id] now.";
    let revision = notum_program::Revision::parse(FileId(7), source);

    // -- Exec
    let out = revision.expand()?;
    let link = out.text.find("@ref").ok_or("missing link")?;
    let after = out.text.find(" now").ok_or("missing trailing text")?;

    // -- Check
    assert_eq!(&source[out.original_span(link..after)], "[#id]");
    assert_eq!(&source[out.original_span(link..after + 4)], "[#id] now");
    assert_eq!(&source[out.original_span(link..link + 1)], "[#");
    assert_eq!(
        out.original_span(after..after),
        source.len() - 5..source.len() - 5
    );
    Ok(())
}

#[test]
fn explicit_code_fences_limit_raw_bytes_and_keep_header_diagnostics() {
    let source = "@let n = 14\n@code(size: n)\n```\n{\n```";
    let err = expand(source).unwrap_err();
    assert_eq!(&source[err.span], "n");
    let source = format!("@code(frame: on)\n~~~\n{}\n~~~", "{".repeat(256 * 1024 + 1));
    assert!(expand(&source).unwrap_err().message.contains("256 KiB"));
}
