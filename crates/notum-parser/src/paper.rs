//! Keep explicit margins across page breaks. Computed margins follow the
//! active sheet, so returning to A4 restores the original measure.
use super::{Args, DEFAULT_MARGIN_MM, DEFAULT_PAPER, PageGeometry, Paper, Result, quantity};
use notum_schema::PaperSize;

pub(super) struct PageSetup {
    pub size: PaperSize,
    margin: Option<f64>,
    margin_x: Option<f64>,
    margin_y: Option<f64>,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self {
            size: DEFAULT_PAPER,
            margin: None,
            margin_x: None,
            margin_y: None,
        }
    }
}

impl PageSetup {
    pub fn geometry(&self, paper: &Paper) -> PageGeometry {
        let PaperSize {
            name,
            width_mm,
            height_mm,
        } = self.size;
        let margin = self.margin.unwrap_or_else(|| {
            if paper.template == "default"
                && width_mm == DEFAULT_PAPER.width_mm
                && height_mm == DEFAULT_PAPER.height_mm
            {
                DEFAULT_MARGIN_MM
            } else if name == "custom" {
                20.
            } else {
                20_f64.min(width_mm.min(height_mm) / 6.)
            }
        });
        PageGeometry {
            width_mm,
            height_mm,
            margin_x_mm: self.margin_x.unwrap_or(margin),
            margin_y_mm: self.margin_y.unwrap_or(margin),
        }
    }

    pub fn apply(&mut self, args: &mut Args<'_>, paper: &Paper) -> Result<PageGeometry> {
        if let Some(name) = args.first.take() {
            self.size = if name == "custom" {
                let (Some(width), Some(height)) =
                    (args.options.remove("width"), args.options.remove("height"))
                else {
                    return Err("custom paper requires both width and height in mm".into());
                };
                let width_mm = quantity(width, "mm")?;
                let height_mm = quantity(height, "mm")?;
                if !(25.0..=500.0).contains(&width_mm) || !(25.0..=500.0).contains(&height_mm) {
                    return Err("custom width and height must each be 25mm to 500mm".into());
                }
                PaperSize {
                    name: "custom",
                    width_mm,
                    height_mm,
                }
            } else {
                notum_schema::paper_size(name)
                    .ok_or("expected a named paper size such as A4, B5 or Letter, or custom")?
            };
        }
        if args.options.contains_key("width") || args.options.contains_key("height") {
            return Err("width and height are only valid for custom paper".into());
        }
        if let Some(value) = args.options.remove("orientation") {
            let swap = match value {
                "portrait" => self.size.width_mm > self.size.height_mm,
                "landscape" => self.size.width_mm < self.size.height_mm,
                _ => return Err("expected orientation: portrait or landscape".into()),
            };
            if swap {
                std::mem::swap(&mut self.size.width_mm, &mut self.size.height_mm);
            }
        }
        if let Some(value) = args.options.remove("margin") {
            self.margin = Some(quantity(value, "mm")?);
            self.margin_x = None;
            self.margin_y = None;
        }
        if let Some(value) = args.options.remove("margin_x") {
            self.margin_x = Some(quantity(value, "mm")?);
        }
        if let Some(value) = args.options.remove("margin_y") {
            self.margin_y = Some(quantity(value, "mm")?);
        }
        let sheet = self.geometry(paper);
        if 2. * sheet.margin_x_mm >= sheet.width_mm || 2. * sheet.margin_y_mm >= sheet.height_mm {
            return Err("no room for columns after margins and gap".into());
        }
        if (paper.tab.is_some() || paper.side_note.is_some()) && sheet.margin_x_mm < 12. {
            return Err("tabs and side notes require at least 12mm margins".into());
        }
        Ok(sheet)
    }

    pub fn set_opening(&mut self, args: &mut Args<'_>, paper: &mut Paper) -> Result<()> {
        let sheet = self.apply(args, paper)?;
        paper.width_mm = sheet.width_mm;
        paper.height_mm = sheet.height_mm;
        paper.margin_mm = sheet.margin_x_mm;
        paper.margin_y_mm =
            (self.margin_x.is_some() || self.margin_y.is_some()).then_some(sheet.margin_y_mm);
        Ok(())
    }
}
