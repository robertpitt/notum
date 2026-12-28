//! Reuse repeated painting, leaving the structure tree, links and reading
//! order on the invoking page. Only record offsets in our own PDF writer.
//! A changed position, colour, font, encoding or spacing changes the key.
use super::{Document, ObjectId, Result, Stream, dictionary};
use notum_page::precision;
use std::{collections::BTreeMap, fmt::Write};

// A varying prefix (for example a list number) may precede shared text.
// Bound the number of alternate cuts independently of paragraph length.
const PREFIX: usize = 4;

struct Run {
    start: usize,
    head: usize,
    text: usize,
    end: usize,
    x: f64,
    y: f64,
    words: Vec<(usize, f64)>,
}

struct Group {
    owner: ObjectId,
    links: usize,
    start: usize,
    end: usize,
    formula: bool,
    label: Option<usize>,
    runs: Vec<Run>,
    patch: Option<(ObjectId, usize)>,
}

#[derive(Default)]
pub(super) struct Page {
    pub enabled: bool,
    open: bool,
    groups: Vec<Group>,
}

impl Page {
    pub fn begin(&mut self, owner: ObjectId, role: &[u8], out: &mut String, links: usize) -> bool {
        self.open = self.enabled && matches!(role, b"P" | b"Formula");
        if !self.open {
            return false;
        }
        // Consecutive lines of one paragraph can share a single marked span.
        // A link inserts its own structure child, so keep that boundary.
        if role == b"P"
            && let Some(last) = self.groups.last()
            && last.owner == owner
            && last.links == links
            && last.end + 4 == out.len()
            && out.ends_with("EMC\n")
        {
            out.truncate(last.end);
            return true;
        }
        self.groups.push(Group {
            owner,
            links,
            start: 0,
            end: 0,
            formula: role == b"Formula",
            label: None,
            runs: vec![],
            patch: None,
        });
        false
    }

    pub fn body(&mut self, start: usize) {
        if self.open {
            self.groups.last_mut().unwrap().start = start;
        }
    }

    pub fn end(&mut self, end: usize) {
        if self.open {
            self.groups.last_mut().unwrap().end = end;
            self.open = false;
        }
    }

    pub fn run(&mut self, start: usize, head: usize, text: usize, x: f64, y: f64, math: bool) {
        if !self.open {
            return;
        }
        let group = self.groups.last_mut().unwrap();
        if group.formula {
            if !math {
                group.label.get_or_insert(start);
            }
        } else if math || group.runs.len() >= 128 {
            self.groups.pop();
            self.open = false;
        } else {
            group.runs.push(Run {
                start,
                head,
                text,
                x,
                y,
                end: 0,
                words: vec![],
            });
        }
    }

    pub fn word(&mut self, offset: usize, pen: f64) {
        if self.open
            && let [line] = self.groups.last_mut().unwrap().runs.as_mut_slice()
            && line.words.len() < PREFIX
        {
            line.words.push((offset, precision::<6>(pen)));
        }
    }

    pub fn close(&mut self, end: usize) {
        if self.open
            && let Some(run) = self.groups.last_mut().unwrap().runs.last_mut()
        {
            run.end = end;
        }
    }
}

impl Group {
    fn y(&self) -> f64 {
        self.runs.first().map_or(0., |line| line.y)
    }

    fn paint(&self, s: &str, cut: usize) -> Option<String> {
        if self.patch.is_some() || self.end < self.start + 512 {
            return None;
        }
        if self.formula {
            // Share only the mathematical ink. The equation number, when
            // present, is independent text in the surrounding marked span.
            let ops = &s[self.start..self.label.unwrap_or(self.end)];
            return (cut == 0
                && ops.len() >= 512
                && ops.lines().all(|op| {
                    (op.starts_with("BT /F") && op.ends_with("]TJ ET")) || op.ends_with(" re f")
                }))
            .then(|| ops.to_owned());
        }
        let first = self.runs.first()?;
        if cut > first.words.len() {
            return None;
        }
        let mut body = String::new();
        let mut cursor = self.start;
        for run in &self.runs {
            // Only a plain, independently coloured text object per line.
            // Leave replacement strings, rotations and other art untouched.
            let colour = s.get(cursor..run.start)?;
            if !colour.starts_with("q ")
                || !colour.ends_with(" rg\n")
                || colour.lines().count() != 1
                || s.get(run.end..run.end + 2)? != "Q\n"
            {
                return None;
            }
            let (text, x) = if run.start == first.start && cut != 0 {
                run.words[cut - 1]
            } else {
                (run.text, run.x)
            };
            body.push_str(&s[cursor..run.head]);
            let y = precision::<5>(run.y - first.y);
            write!(body, "{x} {y} Td[").unwrap();
            cursor = run.end + 2;
            body.push_str(s.get(text..cursor)?);
        }
        (cursor == self.end && body.len() >= 512).then_some(body)
    }

    fn invoke(&self, s: &str, cut: usize, id: ObjectId) -> String {
        let mut out = String::new();
        if self.formula {
            return format!("/R{} Do\n", id.0);
        }
        write!(out, "q 1 0 0 1 0 {} cm ", self.y()).unwrap();
        if cut > 0 {
            let line = &self.runs[0];
            let to = line.words[cut - 1].0;
            let (text, _) = s[line.text..to].rsplit_once('>').unwrap();
            out.push_str(&s[self.start + 2..line.head]);
            write!(out, "{} 0 Td[", line.x).unwrap();
            out.push_str(text);
            out.push_str(">]TJ ET\n");
        }
        writeln!(out, "/R{} Do Q", id.0).unwrap();
        out
    }
}

struct Sheet {
    page: ObjectId,
    stream: ObjectId,
    groups: Vec<Group>,
    width: f64,
    height: f64,
}

impl Sheet {
    fn text<'a>(&self, doc: &'a Document) -> Result<&'a str> {
        Ok(std::str::from_utf8(
            &doc.get_object(self.stream)?.as_stream()?.content,
        )?)
    }
}

#[derive(Default)]
pub(super) struct Forms(Vec<Sheet>);

impl Forms {
    pub fn collect(
        &mut self,
        page: ObjectId,
        stream: ObjectId,
        data: Page,
        width: f64,
        height: f64,
    ) {
        if !data.groups.is_empty() {
            self.0.push(Sheet {
                page,
                stream,
                groups: data.groups,
                width,
                height,
            });
        }
    }

    pub fn apply(mut self, doc: &mut Document, fonts: ObjectId) -> Result<()> {
        // Try longest matches first. A short repeat rarely repays its own
        // stream dictionary and the loss of Flate context on the page.
        let mut resources = None;
        for cut in 0..=PREFIX {
            let mut groups = BTreeMap::new();
            for (i, sheet) in self.0.iter().enumerate() {
                let s = sheet.text(doc)?;
                for (j, group) in sheet.groups.iter().enumerate() {
                    if let Some(key) = group.paint(s, cut) {
                        groups.entry(key).or_insert_with(Vec::new).push((i, j));
                    }
                }
            }
            for (paint, uses) in groups {
                // Repeats on the same page already share a Flate dictionary.
                if uses.chunk_by(|a, b| a.0 == b.0).nth(2).is_none() {
                    continue;
                }
                // The Form's clipping box must include every invoking page.
                let (mut width, mut low, mut high) = (0f64, 0f64, 0f64);
                for &(i, j) in &uses {
                    let sheet = &self.0[i];
                    let y = sheet.groups[j].y();
                    width = width.max(sheet.width);
                    low = low.min(-y);
                    high = high.max(sheet.height - y);
                }
                let face =
                    *resources.get_or_insert_with(|| doc.add_object(dictionary! {"Font"=>fonts}));
                let dict = dictionary! {
                    "Subtype"=>"Form",
                    "BBox"=>vec![0.into(),low.floor().into(),width.ceil().into(),high.ceil().into()],
                    "Resources"=>face
                };
                let id = doc.add_object(Stream::new(dict, paint.into_bytes()));
                for (i, j) in uses {
                    self.0[i].groups[j].patch = Some((id, cut));
                }
            }
        }
        for sheet in self.0 {
            if sheet.groups.iter().all(|g| g.patch.is_none()) {
                continue;
            }
            let s = sheet.text(doc)?;
            let source = s.as_bytes();
            let mut out = vec![];
            let mut cursor = 0;
            for g in &sheet.groups {
                if let Some((id, cut)) = g.patch {
                    out.extend_from_slice(&source[cursor..g.start]);
                    out.extend_from_slice(g.invoke(s, cut, id).as_bytes());
                    cursor = g.label.unwrap_or(g.end);
                }
            }
            out.extend_from_slice(&source[cursor..]);
            doc.get_object_mut(sheet.stream)?
                .as_stream_mut()?
                .set_content(out);
            let resources = doc
                .get_object_mut(sheet.page)?
                .as_dict_mut()?
                .get_mut(b"Resources")?
                .as_dict_mut()?;
            let objects = resources.get_mut(b"XObject")?.as_dict_mut()?;
            for group in sheet.groups {
                if let Some((id, _)) = group.patch {
                    objects.set(format!("R{}", id.0), id);
                }
            }
        }
        Ok(())
    }
}
