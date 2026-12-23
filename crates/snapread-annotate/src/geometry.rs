#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Point) -> f64 {
        ((self.x - other.x).powi(2) + (self.y - other.y).powi(2)).sqrt()
    }

    pub fn clamp(self, bounds: Rect) -> Point {
        Point::new(
            self.x.clamp(bounds.x, bounds.right()),
            self.y.clamp(bounds.y, bounds.bottom()),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn from_points(a: Point, b: Point) -> Self {
        let x = a.x.min(b.x);
        let y = a.y.min(b.y);
        Self {
            x,
            y,
            width: (a.x - b.x).abs(),
            height: (a.y - b.y).abs(),
        }
    }

    pub fn right(self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    pub fn area(self) -> f64 {
        self.width.max(0.0) * self.height.max(0.0)
    }

    pub fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    pub fn contains(self, point: Point) -> bool {
        point.x >= self.x
            && point.x <= self.right()
            && point.y >= self.y
            && point.y <= self.bottom()
    }

    pub fn intersects(self, other: Rect) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    pub fn intersection(self, other: Rect) -> Option<Rect> {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right <= left || bottom <= top {
            None
        } else {
            Some(Rect::new(left, top, right - left, bottom - top))
        }
    }

    pub fn clamp_to(self, bounds: Rect) -> Rect {
        let left = self.x.max(bounds.x).min(bounds.right());
        let top = self.y.max(bounds.y).min(bounds.bottom());
        let right = self.right().max(bounds.x).min(bounds.right());
        let bottom = self.bottom().max(bounds.y).min(bounds.bottom());
        Rect::new(left, top, (right - left).max(0.0), (bottom - top).max(0.0))
    }

    pub fn expand(self, margin: f64) -> Rect {
        Rect::new(
            self.x - margin,
            self.y - margin,
            self.width + margin * 2.0,
            self.height + margin * 2.0,
        )
    }

    pub fn to_pixel_rect(self, bounds: Rect) -> Option<PixelRect> {
        let clamped = self.clamp_to(bounds);
        if clamped.is_empty() {
            return None;
        }
        let x = clamped.x.floor() as i32;
        let y = clamped.y.floor() as i32;
        let right = clamped.right().ceil() as i32;
        let bottom = clamped.bottom().ceil() as i32;
        let width = right - x;
        let height = bottom - y;
        if width <= 0 || height <= 0 {
            None
        } else {
            Some(PixelRect {
                x,
                y,
                width,
                height,
            })
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PixelRect {
    pub fn to_rect(self) -> Rect {
        Rect::new(
            self.x as f64,
            self.y as f64,
            self.width as f64,
            self.height as f64,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewTransform {
    pub offset: Point,
    pub scale: f64,
    pub image_size: (f64, f64),
}

impl ViewTransform {
    pub fn fit(view_width: f64, view_height: f64, image_width: f64, image_height: f64) -> Self {
        if view_width <= 0.0 || view_height <= 0.0 || image_width <= 0.0 || image_height <= 0.0 {
            return Self {
                offset: Point::default(),
                scale: 1.0,
                image_size: (image_width, image_height),
            };
        }
        let scale = (view_width / image_width).min(view_height / image_height);
        let offset = Point::new(
            (view_width - image_width * scale) / 2.0,
            (view_height - image_height * scale) / 2.0,
        );
        Self {
            offset,
            scale,
            image_size: (image_width, image_height),
        }
    }

    pub fn image_to_view(&self, point: Point) -> Point {
        Point::new(
            self.offset.x + point.x * self.scale,
            self.offset.y + point.y * self.scale,
        )
    }

    pub fn view_to_image(&self, point: Point) -> Point {
        if self.scale == 0.0 {
            return Point::default();
        }
        Point::new(
            (point.x - self.offset.x) / self.scale,
            (point.y - self.offset.y) / self.scale,
        )
    }

    pub fn image_rect_to_view(&self, rect: Rect) -> Rect {
        let top_left = self.image_to_view(Point::new(rect.x, rect.y));
        Rect::new(
            top_left.x,
            top_left.y,
            rect.width * self.scale,
            rect.height * self.scale,
        )
    }

    pub fn view_rect_to_image(&self, rect: Rect) -> Rect {
        let top_left = self.view_to_image(Point::new(rect.x, rect.y));
        Rect::new(
            top_left.x,
            top_left.y,
            rect.width / self.scale,
            rect.height / self.scale,
        )
    }
}

pub const MIN_SELECTION_SIZE: f64 = 4.0;
pub const TOOLBAR_GAP: f64 = 8.0;

#[derive(Debug, Clone)]
pub struct SelectionModel {
    bounds: Rect,
    committed: Option<Rect>,
    drag: Option<(Point, Point)>,
}

impl SelectionModel {
    pub fn new(image_width: f64, image_height: f64) -> Self {
        Self {
            bounds: Rect::new(0.0, 0.0, image_width.max(0.0), image_height.max(0.0)),
            committed: None,
            drag: None,
        }
    }

    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn committed(&self) -> Option<Rect> {
        self.committed
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn begin_drag(&mut self, point: Point) {
        let clamped = point.clamp(self.bounds);
        self.drag = Some((clamped, clamped));
    }

    pub fn update_drag(&mut self, point: Point) {
        if let Some((start, _)) = self.drag {
            self.drag = Some((start, point.clamp(self.bounds)));
        }
    }

    pub fn finish_drag(&mut self) -> bool {
        let Some((start, end)) = self.drag.take() else {
            return false;
        };
        let rect = Rect::from_points(start, end).clamp_to(self.bounds);
        if rect.width >= MIN_SELECTION_SIZE && rect.height >= MIN_SELECTION_SIZE {
            self.committed = Some(rect);
            true
        } else {
            false
        }
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }

    pub fn active_rect(&self) -> Option<Rect> {
        match self.drag {
            Some((start, end)) => Some(Rect::from_points(start, end)),
            None => self.committed,
        }
    }

    pub fn clear(&mut self) {
        self.committed = None;
        self.drag = None;
    }
}

pub fn place_toolbar(
    selection: Rect,
    toolbar_size: (f64, f64),
    view_size: (f64, f64),
    gap: f64,
) -> Point {
    let max_x = (view_size.0 - toolbar_size.0).max(0.0);
    let x = selection.x.clamp(0.0, max_x);
    let below = selection.bottom() + gap;
    if below + toolbar_size.1 <= view_size.1 {
        return Point::new(x, below.max(0.0));
    }
    let above = selection.y - gap - toolbar_size.1;
    if above >= 0.0 {
        return Point::new(x, above);
    }
    let top_rect = Rect::new(x, 0.0, toolbar_size.0, toolbar_size.1);
    let bottom_y = (view_size.1 - toolbar_size.1).max(0.0);
    let bottom_rect = Rect::new(x, bottom_y, toolbar_size.0, toolbar_size.1);
    let top_overlap = selection
        .intersection(top_rect)
        .map(Rect::area)
        .unwrap_or(0.0);
    let bottom_overlap = selection
        .intersection(bottom_rect)
        .map(Rect::area)
        .unwrap_or(0.0);
    if bottom_overlap < top_overlap {
        Point::new(x, bottom_y)
    } else {
        Point::new(x, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_normalizes_clamps_and_converts_to_pixels() {
        let rect = Rect::from_points(Point::new(30.0, 40.0), Point::new(10.0, 20.0));
        assert_eq!(rect, Rect::new(10.0, 20.0, 20.0, 20.0));
        assert!(rect.contains(Point::new(15.0, 25.0)));
        assert!(!rect.contains(Point::new(5.0, 25.0)));

        let bounds = Rect::new(0.0, 0.0, 100.0, 80.0);
        let clamped = Rect::new(-5.0, -5.0, 40.0, 30.0).clamp_to(bounds);
        assert_eq!(clamped, Rect::new(0.0, 0.0, 35.0, 25.0));
        let pixels = Rect::new(10.2, 20.7, 20.4, 10.1)
            .to_pixel_rect(bounds)
            .unwrap();
        assert_eq!(
            pixels,
            PixelRect {
                x: 10,
                y: 20,
                width: 21,
                height: 11
            }
        );
        assert!(Rect::new(-20.0, -20.0, 5.0, 5.0)
            .to_pixel_rect(bounds)
            .is_none());
        assert!(rect.intersects(Rect::new(25.0, 25.0, 10.0, 10.0)));
        assert!(!rect.intersects(Rect::new(31.0, 25.0, 10.0, 10.0)));
    }

    #[test]
    fn view_transform_roundtrips_and_letterboxes() {
        let view = ViewTransform::fit(800.0, 600.0, 1600.0, 800.0);
        assert_eq!(view.scale, 0.5);
        assert_eq!(view.offset, Point::new(0.0, 100.0));
        let point = Point::new(400.0, 200.0);
        let mapped = view.image_to_view(point);
        assert_eq!(mapped, Point::new(200.0, 200.0));
        let back = view.view_to_image(mapped);
        assert!((back.x - point.x).abs() < 1e-9 && (back.y - point.y).abs() < 1e-9);
        let rect = view.image_rect_to_view(Rect::new(10.0, 20.0, 100.0, 50.0));
        assert_eq!(rect, Rect::new(5.0, 110.0, 50.0, 25.0));
        assert_eq!(
            view.view_rect_to_image(rect),
            Rect::new(10.0, 20.0, 100.0, 50.0)
        );
    }

    #[test]
    fn view_transform_maps_clicks_for_fractional_scale_and_offset() {
        let view = ViewTransform::fit(1920.0, 1080.0, 2560.0, 1440.0);
        assert!((view.scale - 0.75).abs() < 1e-9);
        assert_eq!(view.offset, Point::new(0.0, 0.0));
        let click = Point::new(960.0, 540.0);
        let image = view.view_to_image(click);
        assert!((image.x - 1280.0).abs() < 1e-6 && (image.y - 720.0).abs() < 1e-6);
        let roundtrip = view.image_to_view(image);
        assert!((roundtrip.x - click.x).abs() < 1e-6 && (roundtrip.y - click.y).abs() < 1e-6);

        let letterboxed = ViewTransform::fit(1000.0, 1000.0, 1600.0, 800.0);
        assert_eq!(letterboxed.scale, 0.625);
        assert_eq!(letterboxed.offset, Point::new(0.0, 250.0));
        assert_eq!(
            letterboxed.view_to_image(Point::new(500.0, 500.0)),
            Point::new(800.0, 400.0)
        );
    }

    #[test]
    fn selection_drag_replaces_committed_and_ignores_tiny_drag() {
        let mut selection = SelectionModel::new(200.0, 100.0);
        assert!(selection.committed().is_none());
        selection.begin_drag(Point::new(20.0, 10.0));
        selection.update_drag(Point::new(120.0, 80.0));
        assert!(selection.finish_drag());
        assert_eq!(
            selection.committed(),
            Some(Rect::new(20.0, 10.0, 100.0, 70.0))
        );

        selection.begin_drag(Point::new(50.0, 50.0));
        selection.update_drag(Point::new(51.0, 51.0));
        assert!(!selection.finish_drag());
        assert_eq!(
            selection.committed(),
            Some(Rect::new(20.0, 10.0, 100.0, 70.0))
        );

        selection.begin_drag(Point::new(150.0, 60.0));
        selection.update_drag(Point::new(250.0, 120.0));
        assert!(selection.finish_drag());
        assert_eq!(
            selection.committed(),
            Some(Rect::new(150.0, 60.0, 50.0, 40.0))
        );
    }

    #[test]
    fn toolbar_placement_avoids_selection_when_space_exists() {
        let view = (1000.0, 800.0);
        let toolbar = (600.0, 50.0);
        let selection = Rect::new(100.0, 100.0, 300.0, 200.0);
        let pos = place_toolbar(selection, toolbar, view, TOOLBAR_GAP);
        assert_eq!(pos, Point::new(100.0, 308.0));
        let toolbar_rect = Rect::new(pos.x, pos.y, toolbar.0, toolbar.1);
        assert!(!selection.intersects(toolbar_rect));

        let low = Rect::new(100.0, 650.0, 300.0, 140.0);
        let pos = place_toolbar(low, toolbar, view, TOOLBAR_GAP);
        assert_eq!(pos, Point::new(100.0, 592.0));
        let toolbar_rect = Rect::new(pos.x, pos.y, toolbar.0, toolbar.1);
        assert!(!low.intersects(toolbar_rect));

        let wide = Rect::new(900.0, 100.0, 80.0, 80.0);
        let pos = place_toolbar(wide, toolbar, view, TOOLBAR_GAP);
        assert!(pos.x <= 400.0);
    }
}
