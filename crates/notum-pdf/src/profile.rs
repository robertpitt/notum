//! Profile-specific metadata and colour settings. Validation belongs to
//! an independent tool run on the delivered bytes, followed by human review.
use super::{Document, Object, ObjectId, Result, Stream, dictionary, pdf_string};

/// A single export target. Supply only approved profiles and a real title.
/// The press proof assumes the artwork already extends through the bleed.
#[derive(Clone, Copy, Default)]
pub enum Profile<'a> {
    #[default]
    Standard,
    Ua1 {
        title: &'a str,
    },
    A2u {
        title: &'a str,
        rgb: &'a [u8],
    },
    Press {
        title: &'a str,
        rgb: &'a [u8],
        cmyk: &'a [u8],
        condition: &'a str,
        bleed_mm: f64,
    },
}

fn icc(doc: &mut Document, bytes: &[u8], printer: bool) -> Result<ObjectId> {
    let signature = if printer { b"CMYK" } else { b"RGB " };
    let invalid = if printer {
        "expected a CMYK printer ICC profile"
    } else {
        "expected an RGB ICC profile"
    };
    if !(132..=16 << 20).contains(&bytes.len())
        || u32::from_be_bytes(bytes[..4].try_into()?) as usize != bytes.len()
        || &bytes[36..40] != b"acsp"
        || !matches!(bytes[8], 2 | 4)
        || (printer && &bytes[12..16] != b"prtr")
        || !matches!(&bytes[12..16], b"mntr" | b"prtr" | b"scnr")
        || &bytes[16..20] != signature
        || !matches!(&bytes[20..24], b"XYZ " | b"Lab ")
    {
        return Err(invalid.into());
    }
    let count = u32::from_be_bytes(bytes[128..132].try_into()?) as usize;
    if count == 0 || count > (bytes.len() - 132) / 12 {
        return Err(invalid.into());
    }
    for entry in bytes[132..].as_chunks::<12>().0.iter().take(count) {
        let offset = u32::from_be_bytes(entry[4..8].try_into()?) as usize;
        let size = u32::from_be_bytes(entry[8..].try_into()?) as usize;
        if offset < 132 + 12 * count || size < 8 || offset.saturating_add(size) > bytes.len() {
            return Err(invalid.into());
        }
    }
    let components = if printer { 4 } else { 3 };
    Ok(doc.add_object(Stream::new(dictionary! {"N"=>components}, bytes.to_vec())))
}

fn intent(
    doc: &mut Document,
    catalog: ObjectId,
    kind: &str,
    name: &str,
    profile: ObjectId,
) -> Result<()> {
    let output = doc.add_object(dictionary! {
        "Type"=>"OutputIntent", "S"=>kind, "OutputConditionIdentifier"=>pdf_string(name),
        "Info"=>pdf_string(name), "DestOutputProfile"=>profile
    });
    doc.get_object_mut(catalog)?
        .as_dict_mut()?
        .set("OutputIntents", vec![Object::from(output)]);
    Ok(())
}

impl Profile<'_> {
    pub(super) fn apply(
        self,
        doc: &mut Document,
        catalog: ObjectId,
        pages: &[ObjectId],
    ) -> Result<()> {
        let print_metadata;
        let (title, identification) = match self {
            Self::Standard => return Ok(()),
            Self::Ua1 { title } => {
                doc.get_object_mut(catalog)?
                    .as_dict_mut()?
                    .set("ViewerPreferences", dictionary! {"DisplayDocTitle"=>true});
                (
                    title,
                    r#"<pdfuaid:part xmlns:pdfuaid="http://www.aiim.org/pdfua/ns/id/">1</pdfuaid:part>"#,
                )
            }
            Self::A2u { title, rgb } => {
                let color = icc(doc, rgb, false)?;
                intent(doc, catalog, "GTS_PDFA1", "Custom RGB", color)?;
                (
                    title,
                    r#"<pdfaid:part xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/">2</pdfaid:part><pdfaid:conformance xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/">U</pdfaid:conformance>"#,
                )
            }
            Self::Press {
                title,
                rgb,
                cmyk,
                condition,
                bleed_mm,
            } => {
                if condition.trim().is_empty()
                    || condition.chars().any(char::is_control)
                    || condition.len() > 512
                {
                    return Err("specify a named printing condition".into());
                }
                let inset = bleed_mm * 72.0 / 25.4;
                if !inset.is_finite() || inset <= 0.0 {
                    return Err("expected a positive bleed in millimetres".into());
                }
                doc.version = "1.6".into();
                let printer = icc(doc, cmyk, true)?;
                let color = icc(doc, rgb, false)?;
                intent(doc, catalog, "GTS_PDFX", condition, printer)?;
                for &page in pages {
                    let dict = doc.get_object_mut(page)?.as_dict_mut()?;
                    let media = dict.get(b"MediaBox")?.as_array()?.clone();
                    let w = f64::from(media[2].as_float()?);
                    let h = f64::from(media[3].as_float()?);
                    if 2.0 * inset >= w.min(h) {
                        return Err("bleed leaves no trim area".into());
                    }
                    dict.set("BleedBox", media);
                    dict.set(
                        "TrimBox",
                        vec![
                            Object::from(inset),
                            inset.into(),
                            (w - inset).into(),
                            (h - inset).into(),
                        ],
                    );
                    let calibrated = vec![Object::from("ICCBased"), color.into()];
                    dict.set(
                        "Group",
                        dictionary! {
                            "Type"=>"Group","S"=>"Transparency","I"=>true,"CS"=>calibrated.clone()
                        },
                    );
                    dict.get_mut(b"Resources")?
                        .as_dict_mut()?
                        .set("ColorSpace", dictionary! {"DefaultRGB"=>calibrated});
                }
                // Identify the requested PDF/X target so an independent
                // preflight can check it. The writer never applies trapping.
                let id = super::serialize::rendition_id(doc, title)?;
                print_metadata = format!(
                    r#"<pdfxid:GTS_PDFXVersion>PDF/X-4</pdfxid:GTS_PDFXVersion>
<pdf:Trapped>False</pdf:Trapped>
<xmpMM:DocumentID>{id}</xmpMM:DocumentID>
<xmpMM:VersionID>1</xmpMM:VersionID>
<xmpMM:RenditionClass>default</xmpMM:RenditionClass>"#
                );
                (title, print_metadata.as_str())
            }
        };
        if title.trim().is_empty() || title.len() > 4096 || title.chars().any(char::is_control) {
            return Err("expected a nonempty publication title up to 4096 bytes".into());
        }
        let title = title
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let namespaces = if matches!(self, Self::Press { .. }) {
            r#" xmlns:pdfxid="http://www.npes.org/pdfx/ns/id/" xmlns:pdf="http://ns.adobe.com/pdf/1.3/" xmlns:xmpMM="http://ns.adobe.com/xap/1.0/mm/""#
        } else {
            ""
        };
        let xml = format!(
            r#"<?xpacket begin="{}" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/"{namespaces}>
<dc:title><rdf:Alt><rdf:li xml:lang="x-default">{title}</rdf:li></rdf:Alt></dc:title>
{identification}
</rdf:Description></rdf:RDF></x:xmpmeta>
<?xpacket end="w"?>"#,
            '\u{feff}'
        );
        roxmltree::Document::parse(&xml)?;
        let metadata = doc.add_object(
            Stream::new(
                dictionary! {"Type"=>"Metadata","Subtype"=>"XML"},
                xml.into_bytes(),
            )
            .with_compression(false),
        );
        doc.get_object_mut(catalog)?
            .as_dict_mut()?
            .set("Metadata", metadata);
        Ok(())
    }
}
