use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use snapread_core::{Result, SnapreadError};
use std::path::Path;

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelState {
    // 兼容旧版与显式 gtk-layer 的位置字段；普通窗口忽略且不再写入。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub user_positioned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

pub fn apply_normal_window_size(state: &mut StateFile, width: i32, height: i32) {
    if width > 0 {
        state.panel.width = Some(width);
    }
    if height > 0 {
        state.panel.height = Some(height);
    }
    state.panel.x = None;
    state.panel.y = None;
    state.panel.user_positioned = false;
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StateFile {
    pub panel: PanelState,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

pub fn load_state(path: &Path) -> StateFile {
    match std::fs::read_to_string(path) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => StateFile::default(),
    }
}

pub fn save_state(path: &Path, state: &StateFile) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| {
                SnapreadError::io(format!("创建状态目录失败: {}", parent.display()), err)
            })?;
        }
    }
    let json = serde_json::to_string_pretty(state)
        .map_err(|err| SnapreadError::Parse(format!("序列化状态失败: {err}")))?;
    let tmp_path = path.with_extension("json.tmp");
    std::fs::write(&tmp_path, json).map_err(|err| {
        SnapreadError::io(format!("写入状态文件失败: {}", tmp_path.display()), err)
    })?;
    std::fs::rename(&tmp_path, path)
        .map_err(|err| SnapreadError::io(format!("保存状态文件失败: {}", path.display()), err))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn test_dir(tag: &str) -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(format!("panel-state-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn state_roundtrip_creates_parent_and_preserves_extra_fields() {
        let dir = test_dir("roundtrip");
        let path = dir.join("nested").join("state.json");
        let mut state = StateFile::default();
        state.panel.x = Some(120);
        state.panel.y = Some(80);
        state.panel.width = Some(1000);
        state.panel.height = Some(600);
        state
            .extra
            .insert("last_mode".into(), Value::String("full".into()));
        state
            .panel
            .extra
            .insert("theme".into(), Value::String("dark".into()));
        save_state(&path, &state).unwrap();

        let loaded = load_state(&path);
        assert_eq!(loaded, state);
        assert_eq!(loaded.extra["last_mode"], "full");
        assert_eq!(loaded.panel.extra["theme"], "dark");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_or_partial_or_corrupt_state_falls_back_safely() {
        let dir = test_dir("compat");
        let missing = dir.join("missing.json");
        assert_eq!(load_state(&missing), StateFile::default());

        let partial = dir.join("partial.json");
        std::fs::write(
            &partial,
            r#"{"panel":{"x":10,"width":800},"legacy_flag":true}"#,
        )
        .unwrap();
        let loaded = load_state(&partial);
        assert_eq!(loaded.panel.x, Some(10));
        assert_eq!(loaded.panel.y, None);
        assert_eq!(loaded.panel.width, Some(800));
        assert_eq!(loaded.extra["legacy_flag"], true);

        let corrupt = dir.join("corrupt.json");
        std::fs::write(&corrupt, "not json").unwrap();
        assert_eq!(load_state(&corrupt), StateFile::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saved_panel_fields_are_readable_without_extra() {
        let dir = test_dir("plain");
        let path = dir.join("state.json");
        std::fs::write(&path, r#"{"panel":{"x":1,"y":2,"width":3,"height":4}}"#).unwrap();
        let loaded = load_state(&path);
        assert_eq!(loaded.panel.x, Some(1));
        assert_eq!(loaded.panel.y, Some(2));
        assert!(!loaded.panel.user_positioned);
        assert_eq!(loaded.panel.width, Some(3));
        assert_eq!(loaded.panel.height, Some(4));
        assert!(loaded.extra.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_state_without_user_positioned_is_not_positioned() {
        let dir = test_dir("legacy-position");
        let path = dir.join("state.json");
        std::fs::write(
            &path,
            r#"{"panel":{"x":1211,"y":656,"width":1100,"height":640}}"#,
        )
        .unwrap();
        let loaded = load_state(&path);
        assert_eq!(loaded.panel.x, Some(1211));
        assert_eq!(loaded.panel.y, Some(656));
        assert!(!loaded.panel.user_positioned);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn user_positioned_roundtrips_as_true() {
        let dir = test_dir("positioned");
        let path = dir.join("state.json");
        let mut state = StateFile::default();
        state.panel.x = Some(300);
        state.panel.y = Some(200);
        state.panel.user_positioned = true;
        save_state(&path, &state).unwrap();

        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("\"user_positioned\": true"));
        assert_eq!(load_state(&path), state);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unpositioned_state_does_not_write_user_positioned_field() {
        let dir = test_dir("unpositioned");
        let path = dir.join("state.json");
        let state = StateFile::default();
        save_state(&path, &state).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("user_positioned"));
        assert_eq!(load_state(&path), state);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn normal_window_state_persists_only_size() {
        let dir = test_dir("normal-window");
        let path = dir.join("state.json");
        let mut state = StateFile::default();
        state.panel.x = Some(300);
        state.panel.y = Some(200);
        state.panel.user_positioned = true;
        state.panel.width = Some(900);
        state.panel.height = Some(500);
        state
            .extra
            .insert("last_mode".into(), Value::String("full".into()));

        apply_normal_window_size(&mut state, 1200, 700);
        save_state(&path, &state).unwrap();

        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("\"width\": 1200"));
        assert!(raw.contains("\"height\": 700"));
        assert!(!raw.contains("\"x\""));
        assert!(!raw.contains("\"y\""));
        assert!(!raw.contains("user_positioned"));
        let loaded = load_state(&path);
        assert_eq!(loaded.panel.width, Some(1200));
        assert_eq!(loaded.panel.height, Some(700));
        assert_eq!(loaded.panel.x, None);
        assert_eq!(loaded.panel.y, None);
        assert!(!loaded.panel.user_positioned);
        assert_eq!(loaded.extra["last_mode"], "full");
        let _ = std::fs::remove_dir_all(dir);
    }
}
