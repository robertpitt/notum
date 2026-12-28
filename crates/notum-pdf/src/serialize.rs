//! Write the complete, generation-zero object graph built by this exporter.
//! lopdf 0.39 sizes its cross-reference table before adding object streams,
//! omitting container offsets on large documents. Assign them before writing.
use super::{Document, Object, Result, Stream, deflate, dictionary};
use lopdf::content::{Content, Operation};
use std::io::Write;

// PDF 1.7, sections 7.5.7–8. The middle field is a byte offset for a
// standalone stream or a container object number for a packed dictionary.
type Entry = [u8; 7];

fn entry(kind: u8, offset: u32, index: u16) -> Entry {
    let [a, b, c, d] = offset.to_be_bytes();
    let [e, f] = index.to_be_bytes();
    [kind, a, b, c, d, e, f]
}

// An operand with no following operator exposes lopdf's ordinary object
// encoding, including name escaping, string quoting and a final separator.
fn encode(object: Object) -> Result<Vec<u8>> {
    Ok(Content {
        operations: [Operation::new("", vec![object])],
    }
    .encode()?)
}

/// One print rendition is a standalone publication. Identify it by the
/// complete object graph before adding its self-referential XMP identifier.
pub(super) fn rendition_id(doc: &Document, title: &str) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(title.as_bytes());
    for ((id, _), object) in &doc.objects {
        hash.update(id.to_be_bytes());
        match object {
            Object::Stream(stream) => {
                hash.update(encode(stream.dict.clone().into())?);
                hash.update(&stream.content);
            }
            other => hash.update(encode(other.clone())?),
        }
    }
    // RFC 9562 UUIDv8 with a content-derived payload.
    let mut bytes = hash.finalize();
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let id = format!("{bytes:x}");
    Ok(format!(
        "uuid:{}-{}-{}-{}-{}",
        &id[..8],
        &id[8..12],
        &id[12..16],
        &id[16..20],
        &id[20..32]
    ))
}

pub(super) fn pack(doc: &mut Document) -> Result<Vec<Entry>> {
    let mut entries = vec![entry(0, 0, u16::MAX); doc.max_id as usize + 1];
    let mut objects = std::mem::take(&mut doc.objects).into_iter().peekable();
    while objects.peek().is_some() {
        let mut header = Vec::new();
        let mut body = Vec::new();
        let mut count = 0u16;
        let container = doc.max_id + 1;
        for ((id, generation), object) in objects.by_ref() {
            if generation != 0 {
                return Err("unexpected PDF object generation".into());
            }
            if matches!(object, Object::Stream(_)) {
                doc.objects.insert((id, 0), object);
                continue;
            }
            entries[id as usize] = entry(2, container, count);
            write!(header, "{id} {} ", body.len())?;
            body.extend_from_slice(&encode(object)?);
            count += 1;
            // Bound the amount a reader has to inflate for random access.
            if count == 256 || body.len() >= 64 * 1024 {
                break;
            }
        }
        if count != 0 {
            let dict =
                dictionary! {"Type"=>"ObjStm","N"=>i64::from(count),"First"=>header.len() as i64};
            header.extend(body);
            doc.add_object(Stream::new(dict, header));
        }
    }
    entries.resize(doc.max_id as usize + 1, entry(0, 0, u16::MAX));
    Ok(entries)
}

fn write_stream(out: &mut Vec<u8>, id: u32, stream: Stream) -> Result<()> {
    writeln!(out, "{id} 0 obj")?;
    out.extend_from_slice(&encode(stream.dict.into())?);
    out.extend_from_slice(b"stream\n");
    out.extend_from_slice(&stream.content);
    out.extend_from_slice(b"\nendstream\nendobj\n");
    Ok(())
}

pub(super) fn finish(doc: Document, mut entries: Vec<Entry>, identify: bool) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    writeln!(out, "%PDF-{}", doc.version)?;
    out.extend_from_slice(b"%\xe2\xe3\xcf\xd3\n");
    for ((id, _), object) in doc.objects {
        let Object::Stream(stream) = object else {
            return Err("unpacked PDF object".into());
        };
        entries[id as usize] = entry(1, out.len().try_into()?, 0);
        write_stream(&mut out, id, stream)?;
    }
    let offset = u32::try_from(out.len())?;
    entries.push(entry(1, offset, 0));
    let mut trailer = doc.trailer;
    if identify {
        use sha2::{Digest, Sha256};
        // A repeatable identifier for the final, compressed object set.
        let id = Object::String(
            Sha256::digest(&out)[..16].to_vec(),
            lopdf::StringFormat::Hexadecimal,
        );
        trailer.set("ID", vec![id.clone(), id]);
    }
    trailer.set("Type", "XRef");
    trailer.set("Size", entries.len() as i64);
    trailer.set("W", vec![1.into(), 4.into(), 2.into()]);
    let xref = cross_reference(trailer, entries)?;
    write_stream(&mut out, doc.max_id + 1, xref)?;
    write!(out, "startxref\n{offset}\n%%EOF\n")?;
    Ok(out)
}

// Object-stream entries usually differ from the previous entry only in
// their final byte. PNG Up is a standard Flate predictor for PDF streams.
fn cross_reference(trailer: lopdf::Dictionary, entries: Vec<Entry>) -> Result<Stream> {
    let mut xref = Stream::new(trailer, entries.into_flattened());
    if xref.content.len() >= 7 * 96 {
        let mut rows = Vec::with_capacity(xref.content.len() / 7 * 8);
        let mut previous = [0; 7];
        for &row in xref.content.as_chunks::<7>().0 {
            rows.push(2);
            rows.extend(
                row.into_iter()
                    .zip(previous)
                    .map(|(a, b)| a.wrapping_sub(b)),
            );
            previous = row;
        }
        let mut delta = Stream::new(xref.dict.clone(), rows);
        deflate(&mut delta)?;
        deflate(&mut xref)?;
        if delta.dict.has(b"Filter") && delta.content.len() + 48 < xref.content.len() {
            delta
                .dict
                .set("DecodeParms", dictionary! {"Predictor"=>12,"Columns"=>7});
            return Ok(delta);
        }
    } else {
        deflate(&mut xref)?;
    }
    Ok(xref)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predictor_round_trips_offsets_and_object_indices() -> Result<()> {
        let entries = (0..1024)
            .map(|n| entry(2, 3000 + n / 256, (n % 256) as u16))
            .collect::<Vec<_>>();
        let stream = cross_reference(dictionary! {}, entries.clone())?;
        assert_eq!(
            stream
                .dict
                .get(b"DecodeParms")?
                .as_dict()?
                .get(b"Predictor")?
                .as_i64()?,
            12
        );
        assert_eq!(stream.get_plain_content()?, entries.into_flattened());
        let small = cross_reference(dictionary! {}, vec![entry(1, 60, 0)])?;
        assert!(!small.dict.has(b"DecodeParms"));
        Ok(())
    }

    #[test]
    fn packed_objects_and_interleaved_streams_round_trip() -> Result<()> {
        let mut doc = Document::with_version("1.7");
        let root = doc.add_object(dictionary! {"Type"=>"Catalog"});
        doc.trailer.set("Root", root);
        for n in 0..600 {
            doc.add_object(dictionary! {"Ordinal"=>n,"Text"=>Object::string_literal("a)b(c\\")});
            if n % 100 == 0 {
                doc.add_object(Stream::new(dictionary! {}, vec![n as u8; 400]));
            }
        }
        let original = doc.objects.clone();
        let entries = pack(&mut doc)?;
        assert_eq!(doc.objects.len(), 9);
        crate::compress_streams(&mut doc)?;
        let bytes = finish(doc, entries, false)?;
        let parsed = Document::load_mem(&bytes)?;
        assert_eq!(parsed.trailer.get(b"Root")?.as_reference()?, root);
        for (id, object) in original {
            let read = parsed.get_object(id)?;
            if let Object::Stream(s) = object {
                assert_eq!(read.as_stream()?.get_plain_content()?, s.content);
            } else {
                assert_eq!(read, &object);
            }
        }
        Ok(())
    }
}
