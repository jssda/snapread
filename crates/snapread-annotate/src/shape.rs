use crate::geometry::{Point, Rect};
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

impl Color {
    pub const fn rgb(r: f64, g: f64, b: f64) -> Self {
        Self { r, g, b }
    }

    pub const RED: Color = Color::rgb(1.0, 0.231, 0.188);
    pub const YELLOW: Color = Color::rgb(1.0, 0.8, 0.0);
    pub const GREEN: Color = Color::rgb(0.204, 0.78, 0.349);
    pub const BLUE: Color = Color::rgb(0.039, 0.518, 1.0);
    pub const WHITE: Color = Color::rgb(1.0, 1.0, 1.0);
    pub const PRESETS: [Color; 5] = [
        Color::RED,
        Color::YELLOW,
        Color::GREEN,
        Color::BLUE,
        Color::WHITE,
    ];

    pub fn rgba(self, alpha: f64) -> (f64, f64, f64, f64) {
        (self.r, self.g, self.b, alpha.clamp(0.0, 1.0))
    }
}

pub const LINE_WIDTHS: [f64; 3] = [2.0, 4.0, 8.0];
pub const HIGHLIGHTER_ALPHA: f64 = 0.35;
pub const TEXT_FONT_SIZE: f64 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Highlighter,
    Arrow,
    Rect,
    Text,
}

impl Tool {
    pub const ALL: [Tool; 5] = [
        Tool::Pen,
        Tool::Highlighter,
        Tool::Arrow,
        Tool::Rect,
        Tool::Text,
    ];
}

#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKind {
    Pen { points: Vec<Point> },
    Highlighter { points: Vec<Point> },
    Arrow { start: Point, end: Point },
    Rect { rect: Rect },
    Text { position: Point, text: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub kind: ShapeKind,
    pub color: Color,
    pub line_width: f64,
}

impl Shape {
    pub fn pen(points: Vec<Point>, color: Color, line_width: f64) -> Self {
        Self {
            kind: ShapeKind::Pen { points },
            color,
            line_width,
        }
    }

    pub fn highlighter(points: Vec<Point>, color: Color, line_width: f64) -> Self {
        Self {
            kind: ShapeKind::Highlighter { points },
            color,
            line_width,
        }
    }

    pub fn arrow(start: Point, end: Point, color: Color, line_width: f64) -> Self {
        Self {
            kind: ShapeKind::Arrow { start, end },
            color,
            line_width,
        }
    }

    pub fn rect(rect: Rect, color: Color, line_width: f64) -> Self {
        Self {
            kind: ShapeKind::Rect { rect },
            color,
            line_width,
        }
    }

    pub fn text(position: Point, text: impl Into<String>, color: Color, line_width: f64) -> Self {
        Self {
            kind: ShapeKind::Text {
                position,
                text: text.into(),
            },
            color,
            line_width,
        }
    }

    pub fn font_size(&self) -> f64 {
        TEXT_FONT_SIZE.max(self.line_width * 2.0)
    }

    pub fn bounds(&self) -> Rect {
        match &self.kind {
            ShapeKind::Pen { points } | ShapeKind::Highlighter { points } => {
                bounds_of_points(points).expand(self.line_width)
            }
            ShapeKind::Arrow { start, end } => {
                Rect::from_points(*start, *end).expand(self.line_width * 3.0)
            }
            ShapeKind::Rect { rect } => rect.expand(self.line_width / 2.0),
            ShapeKind::Text { position, text } => {
                let size = self.font_size();
                let width = (text.chars().count() as f64 * size * 0.6).max(size);
                Rect::new(position.x, position.y, width, size * 1.2)
            }
        }
    }

    pub fn hit_test(&self, point: Point, tolerance: f64) -> bool {
        let tolerance = tolerance.max(0.0);
        match &self.kind {
            ShapeKind::Pen { points } | ShapeKind::Highlighter { points } => {
                let hit_width = self.line_width / 2.0 + tolerance;
                match points.as_slice() {
                    [] => false,
                    [only] => only.distance(point) <= hit_width,
                    [first, rest @ ..] => {
                        let mut previous = *first;
                        for current in rest {
                            if distance_to_segment(point, previous, *current) <= hit_width {
                                return true;
                            }
                            previous = *current;
                        }
                        false
                    }
                }
            }
            ShapeKind::Arrow { start, end } => {
                distance_to_segment(point, *start, *end) <= self.line_width / 2.0 + tolerance
            }
            ShapeKind::Rect { rect } => rect
                .expand(tolerance + self.line_width / 2.0)
                .contains(point),
            ShapeKind::Text { .. } => self.bounds().expand(tolerance).contains(point),
        }
    }
}

fn bounds_of_points(points: &[Point]) -> Rect {
    let Some(first) = points.first() else {
        return Rect::default();
    };
    let mut left = first.x;
    let mut right = first.x;
    let mut top = first.y;
    let mut bottom = first.y;
    for point in points.iter().skip(1) {
        left = left.min(point.x);
        right = right.max(point.x);
        top = top.min(point.y);
        bottom = bottom.max(point.y);
    }
    Rect::new(left, top, right - left, bottom - top)
}

fn distance_to_segment(point: Point, start: Point, end: Point) -> f64 {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length_sq = dx * dx + dy * dy;
    if length_sq <= f64::EPSILON {
        return point.distance(start);
    }
    let t = (((point.x - start.x) * dx + (point.y - start.y) * dy) / length_sq).clamp(0.0, 1.0);
    let projection = Point::new(start.x + t * dx, start.y + t * dy);
    point.distance(projection)
}

#[derive(Debug, Clone, Default)]
pub struct AnnotationState {
    shapes: Vec<Shape>,
}

impl AnnotationState {
    pub fn shapes(&self) -> &[Shape] {
        &self.shapes
    }

    pub fn add(&mut self, shape: Shape) {
        self.shapes.push(shape);
    }

    pub fn undo(&mut self) -> Option<Shape> {
        self.shapes.pop()
    }

    pub fn clear(&mut self) {
        self.shapes.clear();
    }

    pub fn len(&self) -> usize {
        self.shapes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty()
    }

    pub fn hit_test(&self, point: Point, tolerance: f64) -> Option<usize> {
        self.shapes
            .iter()
            .enumerate()
            .rev()
            .find(|(_, shape)| shape.hit_test(point, tolerance))
            .map(|(index, _)| index)
    }
}

pub(crate) fn update_active_shape(shape: &mut Shape, start: Option<Point>, point: Point) {
    match &mut shape.kind {
        ShapeKind::Pen { points } | ShapeKind::Highlighter { points } => {
            if points
                .last()
                .map(|last| last.distance(point) > 1.5)
                .unwrap_or(true)
            {
                points.push(point);
            }
        }
        ShapeKind::Arrow { end, .. } => {
            *end = point;
        }
        ShapeKind::Rect { rect } => {
            if let Some(start) = start {
                *rect = Rect::from_points(start, point);
            }
        }
        ShapeKind::Text { .. } => {}
    }
}

pub(crate) fn shape_is_valid(shape: &Shape) -> bool {
    match &shape.kind {
        ShapeKind::Pen { points } | ShapeKind::Highlighter { points } => !points.is_empty(),
        ShapeKind::Arrow { start, end } => start.distance(*end) >= 1.0,
        ShapeKind::Rect { rect } => rect.width >= 1.0 && rect.height >= 1.0,
        ShapeKind::Text { text, .. } => !text.trim().is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_and_width_presets_match_spec() {
        assert_eq!(Color::PRESETS.len(), 5);
        assert_eq!(LINE_WIDTHS.len(), 3);
        assert_eq!(Tool::ALL.len(), 5);
        assert_eq!(Color::RED.rgba(0.35), (1.0, 0.231, 0.188, 0.35));
    }

    #[test]
    fn undo_stack_and_hit_test_work() {
        let mut state = AnnotationState::default();
        let rect = Shape::rect(
            Rect::new(10.0, 10.0, 50.0, 30.0),
            Color::RED,
            LINE_WIDTHS[1],
        );
        let arrow = Shape::arrow(
            Point::new(100.0, 100.0),
            Point::new(160.0, 100.0),
            Color::BLUE,
            LINE_WIDTHS[1],
        );
        state.add(rect.clone());
        state.add(arrow.clone());
        assert_eq!(state.len(), 2);
        assert_eq!(state.hit_test(Point::new(20.0, 20.0), 1.0), Some(0));
        assert_eq!(state.hit_test(Point::new(130.0, 101.0), 1.0), Some(1));
        assert_eq!(state.hit_test(Point::new(300.0, 300.0), 1.0), None);
        assert_eq!(state.undo(), Some(arrow));
        assert_eq!(state.len(), 1);
        assert_eq!(state.undo(), Some(rect));
        assert!(state.is_empty());
        assert_eq!(state.undo(), None);
    }

    #[test]
    fn pen_highlighter_and_text_geometry() {
        let pen = Shape::pen(
            vec![Point::new(0.0, 0.0), Point::new(10.0, 10.0)],
            Color::WHITE,
            4.0,
        );
        assert!(pen.hit_test(Point::new(5.0, 5.0), 1.0));
        assert!(!pen.hit_test(Point::new(20.0, 0.0), 1.0));
        let highlighter = Shape::highlighter(vec![Point::new(0.0, 0.0)], Color::YELLOW, 8.0);
        assert!(highlighter.hit_test(Point::new(0.0, 0.0), 0.0));
        assert!(!highlighter.hit_test(Point::new(20.0, 0.0), 0.0));
        let text = Shape::text(Point::new(10.0, 20.0), "hello", Color::WHITE, 4.0);
        assert!(text.hit_test(Point::new(15.0, 25.0), 0.0));
        assert!(!text.hit_test(Point::new(200.0, 25.0), 0.0));

        let mut active = Shape::rect(Rect::default(), Color::RED, 4.0);
        update_active_shape(
            &mut active,
            Some(Point::new(10.0, 10.0)),
            Point::new(30.0, 40.0),
        );
        assert_eq!(
            active.kind,
            ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 20.0, 30.0)
            }
        );
        assert!(shape_is_valid(&active));
    }
}
