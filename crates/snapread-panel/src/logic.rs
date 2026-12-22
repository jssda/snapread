use snapread_core::config::CopyMode;
use snapread_core::model::PanelModel;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyTarget {
    Original,
    Translation,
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
}
