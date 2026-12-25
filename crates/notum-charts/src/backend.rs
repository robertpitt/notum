//! Plotters uses integer device coordinates. Keep two decimal places in points
//! and defer all text to the host typesetter.
use kurbo::{BezPath, Circle, Point, Rect, Shape};
use notum_graphics::polyline;
use plotters_backend::{
    BackendColor, BackendCoord as XY, BackendStyle, DrawingBackend, DrawingErrorKind,
};

pub const UNIT: u32 = 100;
pub fn pt(x: i32) -> f64 {
    x as f64 / UNIT as f64
}
fn point((x, y): XY) -> Point {
    Point::new(pt(x), pt(y))
}
pub struct Vector<'a> {
    pub paths: &'a mut String,
    pub size: (u32, u32),
}
type Result = std::result::Result<(), DrawingErrorKind<std::io::Error>>;

impl Vector<'_> {
    fn shape(&mut self, path: BezPath, style: &impl BackendStyle, fill: bool) -> Result {
        let (r, g, b) = style.color().rgb;
        if fill {
            notum_graphics::fill(self.paths, &path, [r, g, b]);
        } else {
            notum_graphics::stroke(
                self.paths,
                &path,
                [r, g, b],
                style.stroke_width() as f64 / UNIT as f64,
            );
        }
        Ok(())
    }
}
impl DrawingBackend for Vector<'_> {
    type ErrorType = std::io::Error;
    fn get_size(&self) -> (u32, u32) {
        self.size
    }
    fn ensure_prepared(&mut self) -> Result {
        Ok(())
    }
    fn present(&mut self) -> Result {
        Ok(())
    }
    fn draw_pixel(&mut self, _: XY, _: BackendColor) -> Result {
        Err(DrawingErrorKind::DrawingError(std::io::Error::other(
            "unexpected raster operation in chart",
        )))
    }
    fn draw_line<S: BackendStyle>(&mut self, a: XY, b: XY, s: &S) -> Result {
        self.draw_path([a, b], s)
    }
    fn draw_path<S: BackendStyle, I: IntoIterator<Item = XY>>(
        &mut self,
        points: I,
        s: &S,
    ) -> Result {
        self.shape(polyline(points.into_iter().map(point)), s, false)
    }
    fn fill_polygon<S: BackendStyle, I: IntoIterator<Item = XY>>(
        &mut self,
        points: I,
        s: &S,
    ) -> Result {
        let mut p = polyline(points.into_iter().map(point));
        if !p.is_empty() {
            p.close_path();
        }
        self.shape(p, s, true)
    }
    fn draw_rect<S: BackendStyle>(&mut self, a: XY, b: XY, s: &S, fill: bool) -> Result {
        self.shape(Rect::from_points(point(a), point(b)).to_path(0.01), s, fill)
    }
    fn draw_circle<S: BackendStyle>(&mut self, p: XY, r: u32, s: &S, fill: bool) -> Result {
        self.shape(
            Circle::new(point(p), r as f64 / 100.).to_path(0.01),
            s,
            fill,
        )
    }
}
