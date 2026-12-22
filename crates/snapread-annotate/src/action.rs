use crate::util::ensure_parent_dir;
use snapread_core::{Result, SnapreadError};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayAction {
    OcrOnly,
    OcrAndTranslate,
    Canceled,
}

impl OverlayAction {
    pub fn action_name(self) -> Option<&'static str> {
        match self {
            Self::OcrOnly => Some("ocr"),
            Self::OcrAndTranslate => Some("both"),
            Self::Canceled => None,
        }
    }

    pub fn from_action_name(value: &str) -> Option<Self> {
        match value.trim() {
            "ocr" => Some(Self::OcrOnly),
            "both" => Some(Self::OcrAndTranslate),
            _ => None,
        }
    }

    pub fn should_translate(self) -> bool {
        matches!(self, Self::OcrAndTranslate)
    }
}

pub fn write_action_file(path: &Path, action: OverlayAction) -> Result<()> {
    let Some(name) = action.action_name() else {
        return Err(SnapreadError::Backend("取消动作不写入 action 文件".into()));
    };
    ensure_parent_dir(path)?;
    std::fs::write(path, name)
        .map_err(|err| SnapreadError::io(format!("写入 action 文件失败: {}", path.display()), err))
}

pub fn read_action_file(path: &Path) -> Result<OverlayAction> {
    let content = std::fs::read_to_string(path).map_err(|err| {
        SnapreadError::io(format!("读取 action 文件失败: {}", path.display()), err)
    })?;
    OverlayAction::from_action_name(&content)
        .ok_or_else(|| SnapreadError::Parse(format!("未知 action 文件内容: {}", content.trim())))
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
            .join(format!("annotate-action-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn action_names_and_translation_decision() {
        assert_eq!(OverlayAction::OcrOnly.action_name(), Some("ocr"));
        assert_eq!(OverlayAction::OcrAndTranslate.action_name(), Some("both"));
        assert_eq!(OverlayAction::Canceled.action_name(), None);
        assert!(!OverlayAction::OcrOnly.should_translate());
        assert!(OverlayAction::OcrAndTranslate.should_translate());
        assert!(!OverlayAction::Canceled.should_translate());
        assert_eq!(
            OverlayAction::from_action_name(" ocr\n"),
            Some(OverlayAction::OcrOnly)
        );
        assert_eq!(
            OverlayAction::from_action_name("both"),
            Some(OverlayAction::OcrAndTranslate)
        );
        assert_eq!(OverlayAction::from_action_name("bogus"), None);
    }

    #[test]
    fn action_file_roundtrip_and_cancel_writes_nothing() {
        let dir = test_dir("roundtrip");
        let path = dir.join("nested").join("action.txt");
        write_action_file(&path, OverlayAction::OcrAndTranslate).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "both");
        assert_eq!(
            read_action_file(&path).unwrap(),
            OverlayAction::OcrAndTranslate
        );

        let ocr_path = dir.join("ocr.txt");
        write_action_file(&ocr_path, OverlayAction::OcrOnly).unwrap();
        assert_eq!(read_action_file(&ocr_path).unwrap(), OverlayAction::OcrOnly);

        let canceled_path = dir.join("canceled.txt");
        assert!(write_action_file(&canceled_path, OverlayAction::Canceled).is_err());
        assert!(!canceled_path.exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
