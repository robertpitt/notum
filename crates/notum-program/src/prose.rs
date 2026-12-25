//! Apply scoped defaults only at ordinary paragraph boundaries.
pub(super) fn paragraph(input: &str) -> Option<usize> {
    let mut length = 0;
    for line in input.split_inclusive('\n') {
        let text = line.trim();
        if text.is_empty()
            || text.starts_with("//")
            || text.starts_with('@')
                && !text.starts_with("@ref(")
                && !text.starts_with("@link(")
                && !text.starts_with("@literal")
                && !notum_syntax::shortcuts::mention(text)
        {
            break;
        }
        length += line.len();
    }
    let body = input[..length].trim_end_matches(['\r', '\n']);
    (!body.is_empty()).then_some(body.len())
}
