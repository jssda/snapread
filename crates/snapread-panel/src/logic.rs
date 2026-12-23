use snapread_core::config::CopyMode;
use snapread_core::model::PanelModel;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyTarget {
    Original,
    Translation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorGeometry {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl MonitorGeometry {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width: width.max(0),
            height: height.max(0),
        }
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelSize {
    pub width: i32,
    pub height: i32,
}

impl PanelSize {
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            width: width.max(0),
            height: height.max(0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

impl Position {
    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pointer {
    pub x: f64,
    pub y: f64,
}

impl Pointer {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

pub fn centered_position(monitor: MonitorGeometry, panel: PanelSize) -> Position {
    let free_width = (monitor.width - panel.width).max(0);
    let free_height = (monitor.height - panel.height).max(0);
    Position::new(monitor.x + free_width / 2, monitor.y + free_height / 2)
}

pub fn clamp_position(position: Position, panel: PanelSize, monitor: MonitorGeometry) -> Position {
    let max_x = monitor.x + (monitor.width - panel.width).max(0);
    let max_y = monitor.y + (monitor.height - panel.height).max(0);
    Position::new(
        position.x.clamp(monitor.x, max_x),
        position.y.clamp(monitor.y, max_y),
    )
}

// 只有用户定位过才使用保存的位置；旧 state 或越出当前显示器时回到居中。
pub fn resolve_initial_position(
    saved: Option<Position>,
    monitor: MonitorGeometry,
    panel: PanelSize,
) -> Position {
    match saved {
        Some(position) if monitor.contains(position.x, position.y) => {
            clamp_position(position, panel, monitor)
        }
        _ => centered_position(monitor, panel),
    }
}

// gtk4-layer-shell 把 margin 原样传给 zwlr_layer_surface_v1.set_margin，与 GTK 几何同为逻辑像素。
pub fn position_to_margin(position: Position, monitor: MonitorGeometry) -> Position {
    Position::new(position.x - monitor.x, position.y - monitor.y)
}

pub fn margin_to_position(margin: Position, monitor: MonitorGeometry) -> Position {
    Position::new(monitor.x + margin.x, monitor.y + margin.y)
}

pub fn max_margin(monitor: MonitorGeometry, panel: PanelSize) -> Position {
    Position::new(
        (monitor.width - panel.width).max(0),
        (monitor.height - panel.height).max(0),
    )
}

pub fn pointer_on_monitor(margin: Position, pointer_in_window: Pointer) -> Pointer {
    Pointer::new(
        f64::from(margin.x) + pointer_in_window.x,
        f64::from(margin.y) + pointer_in_window.y,
    )
}

// 用绝对指针位置计算 margin，避免拖动时窗口位移反过来改变相对 offset 造成反馈环。
pub fn drag_new_margin(
    start_margin: Position,
    start_pointer: Pointer,
    current_pointer: Pointer,
    bounds: Position,
) -> Position {
    let x = (f64::from(start_margin.x) + (current_pointer.x - start_pointer.x)).round() as i32;
    let y = (f64::from(start_margin.y) + (current_pointer.y - start_pointer.y)).round() as i32;
    Position::new(x.clamp(0, bounds.x.max(0)), y.clamp(0, bounds.y.max(0)))
}

pub fn copy_payload(model: &PanelModel, target: CopyTarget) -> String {
    let original = model.original.clone();
    let translation = || {
        model
            .translation
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| model.original.clone())
    };
    match model.copy_mode {
        CopyMode::Text => original,
        CopyMode::Translation => translation(),
        CopyMode::Both => match target {
            CopyTarget::Original => original,
            CopyTarget::Translation => translation(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use snapread_core::config::target_lang_options;

    fn model(copy_mode: CopyMode) -> PanelModel {
        PanelModel {
            original: "hello".into(),
            translation: Some("你好".into()),
            ocr_engine: "rapidocr_py".into(),
            translate_engine: "google".into(),
            target_lang: "zh-CN".into(),
            available_ocr_engines: vec!["rapidocr_py".into(), "llm".into()],
            available_translate_engines: vec!["google".into(), "llm".into()],
            target_langs: target_lang_options(),
            error: None,
            copy_mode,
        }
    }

    #[test]
    fn copy_payload_follows_copy_mode_and_target() {
        let both = model(CopyMode::Both);
        assert_eq!(copy_payload(&both, CopyTarget::Original), "hello");
        assert_eq!(copy_payload(&both, CopyTarget::Translation), "你好");

        let text = model(CopyMode::Text);
        assert_eq!(copy_payload(&text, CopyTarget::Original), "hello");
        assert_eq!(copy_payload(&text, CopyTarget::Translation), "hello");

        let translation = model(CopyMode::Translation);
        assert_eq!(copy_payload(&translation, CopyTarget::Original), "你好");
        assert_eq!(copy_payload(&translation, CopyTarget::Translation), "你好");

        let mut no_translation = model(CopyMode::Both);
        no_translation.translation = None;
        assert_eq!(
            copy_payload(&no_translation, CopyTarget::Translation),
            "hello"
        );
    }

    #[test]
    fn centered_position_uses_focused_monitor_geometry() {
        let primary = MonitorGeometry::new(0, 0, 1920, 1080);
        assert_eq!(
            centered_position(primary, PanelSize::new(1100, 640)),
            Position::new(410, 220)
        );
        let secondary = MonitorGeometry::new(1920, 0, 2560, 1440);
        assert_eq!(
            centered_position(secondary, PanelSize::new(1100, 640)),
            Position::new(2650, 400)
        );
        let tiny = MonitorGeometry::new(100, 50, 800, 600);
        assert_eq!(
            centered_position(tiny, PanelSize::new(1100, 640)),
            Position::new(100, 50)
        );
    }

    #[test]
    fn initial_position_centers_without_saved_and_clamps_or_centers_saved() {
        let monitor = MonitorGeometry::new(0, 0, 1920, 1080);
        let panel = PanelSize::new(1100, 640);
        assert_eq!(
            resolve_initial_position(None, monitor, panel),
            Position::new(410, 220)
        );
        // 位置点在显示器内但面板越界时夹回可见区域。
        assert_eq!(
            resolve_initial_position(Some(Position::new(1500, 900)), monitor, panel),
            Position::new(820, 440)
        );
        // 旧副屏位置在当前显示器外时回到居中。
        assert_eq!(
            resolve_initial_position(Some(Position::new(2500, 200)), monitor, panel),
            Position::new(410, 220)
        );
        assert_eq!(
            resolve_initial_position(Some(Position::new(-200, -100)), monitor, panel),
            Position::new(410, 220)
        );
    }

    #[test]
    fn position_and_margin_convert_in_logical_pixels() {
        let monitor = MonitorGeometry::new(0, 0, 1920, 1080);
        let panel = PanelSize::new(1100, 640);
        let centered = centered_position(monitor, panel);

        assert_eq!(max_margin(monitor, panel), Position::new(820, 440));
        assert_eq!(
            position_to_margin(centered, monitor),
            Position::new(410, 220)
        );
        assert_eq!(
            margin_to_position(Position::new(410, 220), monitor),
            centered
        );

        let secondary = MonitorGeometry::new(1920, 0, 2560, 1440);
        let global = Position::new(2650, 400);
        let margin = position_to_margin(global, secondary);
        assert_eq!(margin, Position::new(730, 400));
        assert_eq!(margin_to_position(margin, secondary), global);
    }

    #[test]
    fn drag_absolute_pointer_is_one_to_one() {
        let start_margin = Position::new(100, 200);
        let bounds = Position::new(1000, 900);
        let start_pointer = pointer_on_monitor(start_margin, Pointer::new(50.0, 30.0));
        let moved_pointer = Pointer::new(start_pointer.x + 120.0, start_pointer.y - 70.0);
        assert_eq!(
            drag_new_margin(start_margin, start_pointer, moved_pointer, bounds),
            Position::new(220, 130)
        );
        let far_left = Pointer::new(start_pointer.x - 500.0, start_pointer.y - 500.0);
        assert_eq!(
            drag_new_margin(start_margin, start_pointer, far_left, bounds),
            Position::new(0, 0)
        );
        let far_right = Pointer::new(start_pointer.x + 5000.0, start_pointer.y + 5000.0);
        assert_eq!(
            drag_new_margin(start_margin, start_pointer, far_right, bounds),
            Position::new(1000, 900)
        );
    }

    #[test]
    fn drag_absolute_pointer_stabilizes_after_window_moves() {
        let start_margin = Position::new(100, 200);
        let bounds = Position::new(1000, 900);
        let start_pointer = pointer_on_monitor(start_margin, Pointer::new(50.0, 40.0));
        assert_eq!(start_pointer, Pointer::new(150.0, 240.0));

        // 指针移动到屏幕 (210, 190)，窗口尚未移动时窗口内坐标为 (110, -10)。
        let before_move = pointer_on_monitor(start_margin, Pointer::new(110.0, -10.0));
        assert_eq!(before_move, Pointer::new(210.0, 190.0));
        let next = drag_new_margin(start_margin, start_pointer, before_move, bounds);
        assert_eq!(next, Position::new(160, 150));

        // 窗口移到 next 后，同一屏幕指针在窗口内坐标变为 (50, 40)，再次计算仍得到 next。
        let after_move = pointer_on_monitor(next, Pointer::new(50.0, 40.0));
        assert_eq!(after_move, Pointer::new(210.0, 190.0));
        assert_eq!(
            drag_new_margin(start_margin, start_pointer, after_move, bounds),
            next
        );
    }
}
