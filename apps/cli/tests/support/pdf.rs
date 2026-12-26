use lopdf::{Dictionary, Document};

/// Inspect semantic roles even when structure elements live in object streams.
pub fn elements<'a>(pdf: &'a Document, role: &'a [u8]) -> impl Iterator<Item = &'a Dictionary> {
    pdf.objects.values().filter_map(move |obj| {
        let dict = obj.as_dict().ok()?;
        (dict.has_type(b"StructElem") && dict.get(b"S").ok()?.as_name().ok()? == role)
            .then_some(dict)
    })
}
