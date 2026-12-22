use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use snapread_core::{Result, SnapreadError};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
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
        assert_eq!(loaded.panel.width, Some(3));
        assert_eq!(loaded.panel.height, Some(4));
        assert!(loaded.extra.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
