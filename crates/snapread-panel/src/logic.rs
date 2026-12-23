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

fn normalized_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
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

// layer-shell 的 margin 按 surface 物理像素生效，而 GTK 的窗口/显示器几何与拖拽 offset 都是应用像素。
pub fn position_to_margin(position: Position, monitor: MonitorGeometry, scale: f64) -> Position {
    let scale = normalized_scale(scale);
    Position::new(
        (((position.x - monitor.x) as f64) * scale).round() as i32,
        (((position.y - monitor.y) as f64) * scale).round() as i32,
    )
}

pub fn margin_to_position(margin: Position, monitor: MonitorGeometry, scale: f64) -> Position {
    let scale = normalized_scale(scale);
    Position::new(
        monitor.x + ((margin.x as f64) / scale).round() as i32,
        monitor.y + ((margin.y as f64) / scale).round() as i32,
    )
}

pub fn max_margin(monitor: MonitorGeometry, panel: PanelSize, scale: f64) -> Position {
    let scale = normalized_scale(scale);
    Position::new(
        (((monitor.width - panel.width).max(0) as f64) * scale).round() as i32,
        (((monitor.height - panel.height).max(0) as f64) * scale).round() as i32,
    )
}

pub fn drag_new_margin(
    start: Position,
    offset_x: f64,
    offset_y: f64,
    scale: f64,
    bounds: Position,
) -> Position {
    let scale = normalized_scale(scale);
    let x = (start.x as f64 + offset_x * scale).round() as i32;
    let y = (start.y as f64 + offset_y * scale).round() as i32;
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
    fn position_and_margin_convert_with_scale() {
        let monitor = MonitorGeometry::new(0, 0, 1920, 1080);
        let panel = PanelSize::new(1100, 640);
        let centered = centered_position(monitor, panel);

        assert_eq!(max_margin(monitor, panel, 1.0), Position::new(820, 440));
        assert_eq!(max_margin(monitor, panel, 2.0), Position::new(1640, 880));
        assert_eq!(
            position_to_margin(centered, monitor, 1.0),
            Position::new(410, 220)
        );
        assert_eq!(
            position_to_margin(centered, monitor, 2.0),
            Position::new(820, 440)
        );
        assert_eq!(
            margin_to_position(Position::new(820, 440), monitor, 2.0),
            centered
        );

        let secondary = MonitorGeometry::new(1920, 0, 2560, 1440);
        let global = Position::new(2650, 400);
        let margin = position_to_margin(global, secondary, 2.0);
        assert_eq!(margin, Position::new(1460, 800));
        assert_eq!(margin_to_position(margin, secondary, 2.0), global);
    }

    #[test]
    fn drag_margin_scale_one_is_one_to_one() {
        let start = Position::new(100, 200);
        let bounds = Position::new(1000, 900);
        assert_eq!(
            drag_new_margin(start, 100.0, -50.0, 1.0, bounds),
            Position::new(200, 150)
        );
        assert_eq!(
            drag_new_margin(start, -500.0, -500.0, 1.0, bounds),
            Position::new(0, 0)
        );
        assert_eq!(
            drag_new_margin(start, 5000.0, 5000.0, 1.0, bounds),
            Position::new(1000, 900)
        );
    }

    #[test]
    fn drag_margin_scale_two_converts_logical_offset_to_physical_margin() {
        let start = Position::new(100, 200);
        let bounds = Position::new(1640, 880);
        // GTK 拖拽 offset 为应用像素；scale=2 时 50 应用像素对应 100 屏幕像素。
        assert_eq!(
            drag_new_margin(start, 50.0, -25.0, 2.0, bounds),
            Position::new(200, 150)
        );
        assert_eq!(
            drag_new_margin(start, 100.0, -50.0, 2.0, bounds),
            Position::new(300, 100)
        );
        assert_eq!(
            drag_new_margin(start, 12.5, 0.0, 2.0, bounds),
            Position::new(125, 200)
        );
        assert_eq!(
            drag_new_margin(start, -5000.0, -5000.0, 2.0, bounds),
            Position::new(0, 0)
        );
        assert_eq!(
            drag_new_margin(start, 5000.0, 5000.0, 2.0, bounds),
            Position::new(1640, 880)
        );
    }
}
