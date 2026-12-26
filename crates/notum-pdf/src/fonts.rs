//! Embed one subset per eligible CFF or TrueType face.
//! All pages and encoding banks for a face share the same font descriptor.
use super::{Result, unicode_hex};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use std::{collections::BTreeMap, fmt::Write};
use subsetter::GlyphRemapper;
use ttf_parser::{Face, GlyphId, Tag};

const FIRST: usize = 33;
const CAPACITY: usize = 256 - FIRST;

// PDF subset names require six uppercase letters, unique within the file.
// Face indices are deterministic and each face has just one subset.
fn subset_tag(mut index: usize) -> String {
    let mut tag = ['A'; 6];
    for c in tag.iter_mut().rev() {
        *c = char::from(b'A' + (index % 26) as u8);
        index /= 26;
    }
    tag.into_iter().collect()
}

type Encoding = (usize, u16, f64);
type Glyph = (GlyphId, Option<String>);

pub(super) struct Font<'a> {
    data: &'a [u8],
    face: Face<'a>,
    codes: BTreeMap<Glyph, Encoding>,
    // Cache repeated unclustered glyphs, including sparse math and CJK IDs.
    // Check the full ID on hits and fall back to the ordered map on collisions.
    common: Box<[Option<(u16, Encoding)>; 256]>,
    banks: Vec<Vec<Glyph>>,
    subset: Option<GlyphRemapper>,
}

impl<'a> Font<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self> {
        let face = Face::parse(data, 0)?;
        let subset = (face.is_subsetting_allowed() && !face.is_variable()).then(GlyphRemapper::new);
        Ok(Self {
            data,
            face,
            subset,
            codes: BTreeMap::new(),
            common: Box::new([None; 256]),
            banks: Vec::new(),
        })
    }

    fn truetype(&self) -> bool {
        self.face.tables().glyf.is_some()
    }
    pub fn code_digits(&self) -> usize {
        if self.truetype() || self.subset.is_some() {
            4
        } else {
            2
        }
    }
    pub fn em(&self) -> f64 {
        self.face.units_per_em().into()
    }

    /// Return resource bank, character code and advance in font units.
    pub fn encode(&mut self, id: u16, cluster: Option<&str>) -> Result<(usize, u16, f64)> {
        let slot = usize::from(id) % self.common.len();
        if cluster.is_none()
            && let Some((cached, encoded)) = self.common[slot]
            && cached == id
        {
            return Ok(encoded);
        }
        let glyph = GlyphId(id);
        let key = (glyph, cluster.map(str::to_owned));
        if let Some(encoded) = self.codes.get(&key) {
            if cluster.is_none() {
                self.common[slot] = Some((id, *encoded));
            }
            return Ok(*encoded);
        }
        let advance = self
            .face
            .glyph_hor_advance(glyph)
            .ok_or("font lacks glyph")?;
        let tt = self.truetype();
        let cid = self.subset.as_mut().map(|ids| ids.remap(id));
        let (bank, code) = if let (false, Some(cid)) = (tt, cid) {
            // A CID-keyed CFF subset uses Identity-H. Alternate spellings of
            // the same glyph get independent ToUnicode maps for the same CID.
            // Custom one-byte CMaps break PDFKit selection and search.
            let bank = self
                .codes
                .range((glyph, None)..)
                .take_while(|((g, _), _)| *g == glyph)
                .count();
            (bank, cid)
        } else {
            let n = self.codes.len();
            (n / CAPACITY, (FIRST + n % CAPACITY) as u16)
        };
        if bank == self.banks.len() {
            self.banks.push(Vec::new());
        }
        self.banks[bank].push(key.clone());
        let encoded = (bank, code, advance.into());
        self.codes.insert(key, encoded);
        if cluster.is_none() {
            self.common[slot] = Some((id, encoded));
        }
        Ok(encoded)
    }

    fn characters(&self) -> Vec<Option<char>> {
        // Glyph IDs are dense within a face. Keep the first Unicode mapping
        // for each ID, including potential base glyphs for named alternates.
        let mut chars = vec![None; usize::from(self.face.number_of_glyphs())];
        if let Some(cmap) = self.face.tables().cmap {
            for sub in cmap.subtables.into_iter().filter(|t| t.is_unicode()) {
                sub.codepoints(|cp| {
                    if let (Some(id), Some(c)) = (sub.glyph_index(cp), char::from_u32(cp))
                        && let Some(slot) = chars.get_mut(usize::from(id.0))
                    {
                        slot.get_or_insert(c);
                    }
                });
                // Many fonts repeat the same mappings in several subtables.
                if self.banks.iter().flatten().all(|(glyph, cluster)| {
                    cluster.is_some()
                        || chars.get(usize::from(glyph.0)).is_some_and(Option::is_some)
                }) {
                    break;
                }
            }
        }
        chars
    }

    fn program(&self, name: &str) -> Result<Stream> {
        let f = &self.face;
        if self.data.starts_with(b"ttcf") {
            return Err("font collections need an individual font file for PDF".into());
        }
        // Latin Modern sets both Preview & Print and Editable. ttf-parser
        // reports None for this combination, so check it explicitly.
        let allowed = match f.permissions() {
            Some(ttf_parser::Permissions::Restricted) => false,
            Some(_) => true,
            None => f
                .raw_face()
                .table(Tag::from_bytes(b"OS/2"))
                .and_then(|os| os.get(9))
                .is_some_and(|flags| flags & 0xf == 0xc),
        };
        if !allowed || !f.is_outline_embedding_allowed() {
            return Err(format!("font {name} disallows outline embedding").into());
        }
        let tt = self.truetype();
        let program = self
            .subset
            .as_ref()
            .map(|ids| {
                subsetter::subset(self.data, 0, ids)
                    .map_err(|e| format!("cannot subset font {name}: {e}"))
            })
            .transpose()?;
        let stream = if tt {
            let bytes = program.unwrap_or_else(|| self.data.to_vec());
            Stream::new(dictionary! {"Length1"=>bytes.len() as i64}, bytes)
        } else {
            let tag = Tag::from_bytes(b"CFF ");
            let (table, subtype) = match &program {
                Some(bytes) => (
                    ttf_parser::RawFace::parse(bytes, 0)?.table(tag),
                    "CIDFontType0C",
                ),
                None => (f.raw_face().table(tag), "Type1C"),
            };
            let bytes = table.ok_or("expected an OpenType CFF or TrueType font program")?;
            Stream::new(dictionary! {"Subtype"=>subtype}, bytes.to_vec())
        };
        Ok(stream)
    }

    fn widths(&self, glyphs: impl Iterator<Item = GlyphId>) -> Result<Vec<Object>> {
        let scale = 1000. / self.em();
        glyphs
            .map(|glyph| {
                let width = self.face.glyph_hor_advance(glyph).ok_or("glyph width")?;
                Ok(Object::from(f64::from(width) * scale))
            })
            .collect()
    }

    pub fn embed(&self, doc: &mut Document, fonts: &mut Dictionary, index: usize) -> Result<()> {
        if self.banks.is_empty() {
            return Ok(());
        }
        let f = &self.face;
        let mut name = f
            .names()
            .into_iter()
            .find(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME && n.is_unicode())
            .and_then(|n| n.to_string())
            .ok_or("missing PostScript name")?;
        let tt = self.truetype();
        let subset_ids = &self.subset;
        let stream = doc.add_object(self.program(&name)?);
        if subset_ids.is_some() {
            name = format!("{}+{name}", subset_tag(index));
        }
        let bbox = f.global_bounding_box();
        let scale = 1000. / self.em();
        let metric = |n: i16| Object::from(f64::from(n) * scale);
        let mut properties = dictionary! {
            "Type"=>"FontDescriptor", "FontName"=>name.as_str(),
            "Flags"=>if f.is_italic(){98}else{34},
            "FontBBox"=>vec![metric(bbox.x_min),metric(bbox.y_min),metric(bbox.x_max),metric(bbox.y_max)],
            "Ascent"=>metric(f.ascender()), "Descent"=>metric(f.descender()),
            "CapHeight"=>metric(f.capital_height().unwrap_or(f.ascender())),
            "ItalicAngle"=>f.italic_angle(), "StemV"=>if f.is_bold(){120}else{80}
        };
        properties.set(if tt { "FontFile2" } else { "FontFile3" }, stream);
        let descriptor = doc.add_object(properties);
        let cff_sub = if let (false, Some(ids)) = (tt, subset_ids) {
            // The subsetter emits a CID-keyed CFF with CID == remapped GID.
            // Widths are keyed by CID, independent of the text's bank and code.
            let widths = self.widths(ids.remapped_gids().map(GlyphId))?;
            let child = doc.add_object(dictionary! {
                "Type"=>"Font","Subtype"=>"CIDFontType0","BaseFont"=>name.as_str(),
                "CIDSystemInfo"=>identity(),
                "FontDescriptor"=>descriptor,"W"=>vec![0.into(), Object::Array(widths)]
            });
            Some((ids, child))
        } else {
            None
        };
        let chars = if self
            .banks
            .iter()
            .flatten()
            .any(|(_, cluster)| cluster.is_none())
        {
            self.characters()
        } else {
            Vec::new()
        };
        let by_id = |g: GlyphId| chars.get(usize::from(g.0)).copied().flatten();
        for (bank, chunk) in self.banks.iter().enumerate() {
            let mut cmap = String::from(
                "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Notum-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n",
            );
            let digits = self.code_digits();
            if digits == 4 {
                cmap = cmap.replace("<00> <FF>", "<0000> <FFFF>");
            }
            for (group, items) in chunk.chunks(100).enumerate() {
                writeln!(cmap, "{} beginbfchar", items.len())?;
                for (i, (glyph, cluster)) in items.iter().enumerate() {
                    let text = match cluster.as_deref() {
                        Some("") => unicode_hex("\u{200b}"),
                        Some(source) => unicode_hex(source),
                        None => {
                            let ch = by_id(*glyph)
                                .or_else(|| {
                                    let (base, _) = f.glyph_name(*glyph)?.split_once('.')?;
                                    by_id(f.glyph_index_by_name(base)?)
                                })
                                .unwrap_or('\u{fffd}');
                            let mut buf = [0; 4];
                            unicode_hex(match ch {
                                'ﬀ' => "ff",
                                'ﬁ' => "fi",
                                'ﬂ' => "fl",
                                'ﬃ' => "ffi",
                                'ﬄ' => "ffl",
                                _ => ch.encode_utf8(&mut buf),
                            })
                        }
                    };
                    let code = match cff_sub {
                        Some((ids, _)) => ids.get(glyph.0).ok_or("missing subset glyph")?,
                        None => (FIRST + group * 100 + i) as u16,
                    };
                    writeln!(cmap, "<{code:0digits$X}> <{text}>")?;
                }
                cmap.push_str("endbfchar\n");
            }
            cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
            let mapping = doc.add_object(Stream::new(dictionary! {}, cmap.into_bytes()));
            let id = if let Some((_, child)) = cff_sub {
                doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type0",
                "BaseFont"=>name.as_str(),"Encoding"=>"Identity-H",
                "DescendantFonts"=>vec![child.into()],"ToUnicode"=>mapping})
            } else if tt {
                let widths = self.widths(chunk.iter().map(|(glyph, _)| *glyph))?;
                let mut glyph_ids = vec![0u8; FIRST * 2];
                for (glyph, _) in chunk {
                    // Multiple Unicode clusters can select the same glyph.
                    // Each code keeps its ToUnicode entry while the compressed
                    // font program contains just one copy of its outline.
                    let id = match subset_ids {
                        Some(ids) => ids.get(glyph.0).ok_or("missing subset glyph")?,
                        None => glyph.0,
                    };
                    glyph_ids.extend(id.to_be_bytes());
                }
                let gid_map = doc.add_object(Stream::new(dictionary! {}, glyph_ids));
                let descendant=doc.add_object(dictionary!{
                    "Type"=>"Font","Subtype"=>"CIDFontType2", "BaseFont"=>name.as_str(),
                    "CIDSystemInfo"=>identity(),
                    "CIDToGIDMap"=>gid_map,"FontDescriptor"=>descriptor,"W"=>vec![(FIRST as i64).into(), Object::Array(widths)]
                });
                doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type0","BaseFont"=>name.as_str(),
                    "Encoding"=>"Identity-H","DescendantFonts"=>vec![descendant.into()],"ToUnicode"=>mapping})
            } else {
                let widths = self.widths(chunk.iter().map(|(glyph, _)| *glyph))?;
                let mut differences = vec![Object::from(FIRST as i64)];
                for (glyph, _) in chunk {
                    let key = f.glyph_name(*glyph).ok_or("unnamed CFF glyph")?;
                    differences.push(Object::Name(key.as_bytes().to_vec()));
                }
                doc.add_object(dictionary!{
                "Type"=>"Font","Subtype"=>"Type1","BaseFont"=>name.as_str(),
                "FontDescriptor"=>descriptor, "ToUnicode"=>mapping,
                "FirstChar"=>FIRST as i64, "LastChar"=>(FIRST+chunk.len()-1) as i64,
                "Widths"=>widths, "Encoding"=>dictionary!{"Type"=>"Encoding","Differences"=>differences}
            })
            };
            fonts.set(format!("F{index}_{bank}"), id);
        }
        Ok(())
    }
}

fn identity() -> Dictionary {
    dictionary! {"Registry"=>Object::string_literal("Adobe"), "Ordering"=>Object::string_literal("Identity"),"Supplement"=>0}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_mapping_reaches_supplementary_math_characters() {
        let bytes = notum_fonts::math_face(std::path::Path::new("")).unwrap();
        let mut font = Font::new(&bytes).unwrap();
        let symbols = ['A', '𝐀'].map(|ch| (ch, font.face.glyph_index(ch).unwrap().0));
        for (_, id) in symbols {
            font.encode(id, None).unwrap();
        }
        let chars = font.characters();
        for (ch, id) in symbols {
            assert_eq!(chars[usize::from(id)], Some(ch));
        }
    }

    #[test]
    fn colliding_glyph_ids_and_explicit_clusters_keep_their_encodings() {
        let mut font = Font::new(notum_fonts::regular_face()).unwrap();
        let first = font.encode(1, None).unwrap();
        let second = font.encode(257, None).unwrap();
        let alternate = font.encode(257, Some("alt")).unwrap();
        assert_ne!(first.1, second.1);
        assert_ne!(alternate.0, second.0);
        assert_eq!(font.encode(257, None).unwrap(), second);
        assert_eq!(font.encode(1, None).unwrap(), first);
        assert_eq!(font.encode(257, None).unwrap(), second);
        assert_eq!(font.encode(257, Some("alt")).unwrap(), alternate);
        assert_eq!(font.codes.len(), 3);
    }

    #[test]
    fn cff_embedding_respects_os2_permissions() {
        let bytes = notum_fonts::regular_face();
        let face = Face::parse(bytes, 0).unwrap();
        let fs_type = face
            .raw_face()
            .table_records
            .into_iter()
            .find(|r| r.tag == Tag::from_bytes(b"OS/2"))
            .unwrap()
            .offset as usize
            + 8;
        let with_flags = |flags: u16| {
            let mut data = bytes.to_vec();
            data[fs_type..fs_type + 2].copy_from_slice(&flags.to_be_bytes());
            let mut font = Font::new(&data)?;
            font.encode(1, None)?;
            font.program("test")
        };
        // No subsetting still permits embedding the full name-keyed CFF.
        let file = with_flags(0x0100).unwrap();
        assert_eq!(
            file.dict.get(b"Subtype").unwrap().as_name().unwrap(),
            b"Type1C"
        );
        assert_eq!(
            file.content,
            face.raw_face().table(Tag::from_bytes(b"CFF ")).unwrap()
        );
        assert!(with_flags(0x0002).is_err()); // Restricted.
        assert!(with_flags(0x0200).is_err()); // Bitmap only.
    }
}
