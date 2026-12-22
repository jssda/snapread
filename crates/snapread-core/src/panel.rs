use crate::model::{PanelModel, RerunRequest};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelStage {
    Ocr,
    Translate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelPhase {
    Recognizing,
    Translating,
    Idle,
    Failed,
}

impl PanelPhase {
    pub fn is_busy(self) -> bool {
        matches!(self, Self::Recognizing | Self::Translating)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelUpdate {
    Started { stage: PanelStage },
    OcrReady { original: String },
    OcrOnlyReady { original: String },
    TranslationReady { translation: String },
    Failed { stage: PanelStage, error: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RerunPlan {
    TranslateOnly,
    OcrAndTranslate,
    OcrOnly,
}

pub fn decide_rerun_plan(
    has_original: bool,
    current_ocr_engine: &str,
    requested_ocr_engine: Option<&str>,
) -> RerunPlan {
    let ocr_changed = requested_ocr_engine.is_some_and(|engine| engine != current_ocr_engine);
    if has_original && !ocr_changed {
        RerunPlan::TranslateOnly
    } else {
        RerunPlan::OcrAndTranslate
    }
}

pub fn plan_for_request(model: &PanelModel, request: &RerunRequest) -> RerunPlan {
    decide_rerun_plan(
        !model.original.is_empty(),
        &model.ocr_engine,
        request.ocr_engine.as_deref(),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelViewState {
    pub original: String,
    pub translation: Option<String>,
    pub phase: PanelPhase,
    pub error: Option<String>,
    pub failed_stage: Option<PanelStage>,
}

impl PanelViewState {
    pub fn from_model(model: &PanelModel) -> Self {
        let phase = if model.error.is_some() {
            PanelPhase::Failed
        } else if model.original.is_empty() && model.translation.is_none() {
            PanelPhase::Recognizing
        } else {
            PanelPhase::Idle
        };
        Self {
            original: model.original.clone(),
            translation: model.translation.clone(),
            phase,
            error: model.error.clone(),
            failed_stage: None,
        }
    }

    pub fn begin_job(&mut self, plan: RerunPlan) {
        self.phase = match plan {
            RerunPlan::OcrAndTranslate | RerunPlan::OcrOnly => PanelPhase::Recognizing,
            RerunPlan::TranslateOnly => PanelPhase::Translating,
        };
        self.translation = None;
        self.error = None;
        self.failed_stage = None;
    }

    pub fn apply(&mut self, update: PanelUpdate) {
        match update {
            PanelUpdate::Started { stage } => {
                self.phase = match stage {
                    PanelStage::Ocr => PanelPhase::Recognizing,
                    PanelStage::Translate => PanelPhase::Translating,
                };
                if matches!(stage, PanelStage::Translate) {
                    self.translation = None;
                }
                self.error = None;
                self.failed_stage = None;
            }
            PanelUpdate::OcrReady { original } => {
                self.original = original;
                self.translation = None;
                self.phase = PanelPhase::Translating;
                self.error = None;
                self.failed_stage = None;
            }
            PanelUpdate::OcrOnlyReady { original } => {
                self.original = original;
                self.translation = None;
                self.phase = PanelPhase::Idle;
                self.error = None;
                self.failed_stage = None;
            }
            PanelUpdate::TranslationReady { translation } => {
                self.translation = Some(translation);
                self.phase = PanelPhase::Idle;
                self.error = None;
                self.failed_stage = None;
            }
            PanelUpdate::Failed { stage, error } => {
                // 失败保留已有原文, 清掉旧译文避免显示与当前语言不符的内容。
                self.translation = None;
                self.phase = PanelPhase::Failed;
                self.error = Some(error);
                self.failed_stage = Some(stage);
            }
        }
    }

    pub fn is_busy(&self) -> bool {
        self.phase.is_busy()
    }

    pub fn controls_enabled(&self) -> bool {
        !self.is_busy()
    }

    pub fn can_copy_original(&self) -> bool {
        !self.is_busy() && !self.original.is_empty()
    }

    pub fn can_copy_translation(&self) -> bool {
        !self.is_busy()
            && self
                .translation
                .as_deref()
                .is_some_and(|text| !text.is_empty())
    }

    pub fn status_key(&self) -> Option<&'static str> {
        match self.phase {
            PanelPhase::Recognizing => Some("panel.loading"),
            PanelPhase::Translating => Some("panel.translating"),
            PanelPhase::Idle | PanelPhase::Failed => None,
        }
    }

    pub fn translation_placeholder_key(&self) -> Option<&'static str> {
        match self.phase {
            PanelPhase::Translating => Some("panel.translating"),
            PanelPhase::Recognizing | PanelPhase::Idle | PanelPhase::Failed => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelJob {
    pub plan: RerunPlan,
    pub image: PathBuf,
    pub original: Option<String>,
    pub ocr_engine: String,
    pub translate_engine: String,
    pub target_lang: String,
}

impl PanelJob {
    pub fn ocr_and_translate(
        image: PathBuf,
        ocr_engine: String,
        translate_engine: String,
        target_lang: String,
    ) -> Self {
        Self {
            plan: RerunPlan::OcrAndTranslate,
            image,
            original: None,
            ocr_engine,
            translate_engine,
            target_lang,
        }
    }

    pub fn translate_only(
        image: PathBuf,
        original: String,
        ocr_engine: String,
        translate_engine: String,
        target_lang: String,
    ) -> Self {
        Self {
            plan: RerunPlan::TranslateOnly,
            image,
            original: Some(original),
            ocr_engine,
            translate_engine,
            target_lang,
        }
    }

    pub fn ocr_only(
        image: PathBuf,
        ocr_engine: String,
        translate_engine: String,
        target_lang: String,
    ) -> Self {
        Self {
            plan: RerunPlan::OcrOnly,
            image,
            original: None,
            ocr_engine,
            translate_engine,
            target_lang,
        }
    }
}

pub trait PanelWorker: Send + Sync {
    fn start(&self, job: PanelJob);
}

pub trait PanelJobRunner: Send + Sync {
    fn run(&self, job: PanelJob, updates: &PanelUpdateSender);
}

#[derive(Clone)]
pub struct PanelUpdateSender {
    tx: Sender<PanelUpdate>,
}

impl PanelUpdateSender {
    pub fn new(tx: Sender<PanelUpdate>) -> Self {
        Self { tx }
    }

    pub fn send(&self, update: PanelUpdate) {
        let _ = self.tx.send(update);
    }
}

pub fn panel_update_channel() -> (Sender<PanelUpdate>, Receiver<PanelUpdate>) {
    mpsc::channel()
}

pub struct ThreadPanelWorker {
    runner: Arc<dyn PanelJobRunner>,
    sender: Mutex<PanelUpdateSender>,
}

impl ThreadPanelWorker {
    pub fn new(runner: Arc<dyn PanelJobRunner>, tx: Sender<PanelUpdate>) -> Self {
        Self {
            runner,
            sender: Mutex::new(PanelUpdateSender::new(tx)),
        }
    }
}

impl PanelWorker for ThreadPanelWorker {
    fn start(&self, job: PanelJob) {
        let runner = Arc::clone(&self.runner);
        let sender = self
            .sender
            .lock()
            .expect("panel update sender poisoned")
            .clone();
        std::thread::spawn(move || runner.run(job, &sender));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{target_lang_options, CopyMode};
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Duration;

    fn model(original: &str, translation: Option<&str>) -> PanelModel {
        PanelModel {
            original: original.into(),
            translation: translation.map(str::to_string),
            ocr_engine: "rapidocr_py".into(),
            translate_engine: "google".into(),
            target_lang: "zh-CN".into(),
            available_ocr_engines: vec!["rapidocr_py".into(), "llm".into()],
            available_translate_engines: vec!["google".into(), "llm".into()],
            target_langs: target_lang_options(),
            error: None,
            copy_mode: CopyMode::Both,
        }
    }

    #[test]
    fn loading_state_transitions_through_ocr_and_translation() {
        let mut state = PanelViewState::from_model(&model("", None));
        assert_eq!(state.phase, PanelPhase::Recognizing);
        assert_eq!(state.status_key(), Some("panel.loading"));
        assert!(state.is_busy());
        assert!(!state.controls_enabled());
        assert!(!state.can_copy_original());
        assert!(!state.can_copy_translation());

        state.apply(PanelUpdate::Started {
            stage: PanelStage::Ocr,
        });
        assert_eq!(state.phase, PanelPhase::Recognizing);

        state.apply(PanelUpdate::OcrReady {
            original: "hello".into(),
        });
        assert_eq!(state.original, "hello");
        assert_eq!(state.phase, PanelPhase::Translating);
        assert_eq!(state.status_key(), Some("panel.translating"));
        assert_eq!(
            state.translation_placeholder_key(),
            Some("panel.translating")
        );
        assert!(state.is_busy());
        assert!(!state.can_copy_original());
        assert!(state.translation.is_none());

        state.apply(PanelUpdate::TranslationReady {
            translation: "你好".into(),
        });
        assert_eq!(state.phase, PanelPhase::Idle);
        assert_eq!(state.translation.as_deref(), Some("你好"));
        assert_eq!(state.status_key(), None);
        assert_eq!(state.translation_placeholder_key(), None);
        assert!(state.controls_enabled());
        assert!(state.can_copy_original());
        assert!(state.can_copy_translation());
    }

    #[test]
    fn failure_keeps_original_and_exposes_error() {
        let mut state = PanelViewState::from_model(&model("", None));
        state.apply(PanelUpdate::OcrReady {
            original: "hello".into(),
        });
        state.apply(PanelUpdate::Started {
            stage: PanelStage::Translate,
        });
        state.apply(PanelUpdate::Failed {
            stage: PanelStage::Translate,
            error: "network down".into(),
        });
        assert_eq!(state.original, "hello");
        assert!(state.translation.is_none());
        assert_eq!(state.phase, PanelPhase::Failed);
        assert_eq!(state.error.as_deref(), Some("network down"));
        assert_eq!(state.failed_stage, Some(PanelStage::Translate));
        assert!(state.controls_enabled());
        assert!(state.can_copy_original());
        assert!(!state.can_copy_translation());

        let mut rerun_ocr_failed = PanelViewState::from_model(&model("old text", Some("旧译文")));
        rerun_ocr_failed.begin_job(RerunPlan::OcrAndTranslate);
        assert_eq!(rerun_ocr_failed.original, "old text");
        assert!(rerun_ocr_failed.translation.is_none());
        rerun_ocr_failed.apply(PanelUpdate::Failed {
            stage: PanelStage::Ocr,
            error: "ocr failed".into(),
        });
        assert_eq!(rerun_ocr_failed.original, "old text");
        assert_eq!(rerun_ocr_failed.phase, PanelPhase::Failed);
        assert_eq!(rerun_ocr_failed.failed_stage, Some(PanelStage::Ocr));
        assert_eq!(rerun_ocr_failed.error.as_deref(), Some("ocr failed"));
    }

    #[test]
    fn begin_job_sets_loading_phase_and_clears_previous_result_state() {
        let mut state = PanelViewState::from_model(&model("hello", Some("你好")));
        assert_eq!(state.phase, PanelPhase::Idle);

        state.error = Some("old error".into());
        state.begin_job(RerunPlan::TranslateOnly);
        assert_eq!(state.phase, PanelPhase::Translating);
        assert_eq!(state.original, "hello");
        assert!(state.translation.is_none());
        assert!(state.error.is_none());
        assert_eq!(
            state.translation_placeholder_key(),
            Some("panel.translating")
        );

        state.begin_job(RerunPlan::OcrAndTranslate);
        assert_eq!(state.phase, PanelPhase::Recognizing);
        assert_eq!(state.original, "hello");
        assert!(state.translation.is_none());
    }

    #[test]
    fn rerun_plan_depends_on_original_and_ocr_engine_change() {
        assert_eq!(
            decide_rerun_plan(true, "rapidocr_py", Some("rapidocr_py")),
            RerunPlan::TranslateOnly
        );
        assert_eq!(
            decide_rerun_plan(true, "rapidocr_py", Some("llm")),
            RerunPlan::OcrAndTranslate
        );
        assert_eq!(
            decide_rerun_plan(false, "rapidocr_py", Some("rapidocr_py")),
            RerunPlan::OcrAndTranslate
        );
        assert_eq!(
            decide_rerun_plan(true, "rapidocr_py", None),
            RerunPlan::TranslateOnly
        );

        let current = model("hello", Some("你好"));
        let lang_only = RerunRequest {
            ocr_engine: Some("rapidocr_py".into()),
            translate_engine: Some("google".into()),
            target_lang: Some("ja".into()),
        };
        assert_eq!(
            plan_for_request(&current, &lang_only),
            RerunPlan::TranslateOnly
        );

        let ocr_changed = RerunRequest {
            ocr_engine: Some("llm".into()),
            translate_engine: Some("google".into()),
            target_lang: Some("zh-CN".into()),
        };
        assert_eq!(
            plan_for_request(&current, &ocr_changed),
            RerunPlan::OcrAndTranslate
        );

        let empty = model("", None);
        assert_eq!(
            plan_for_request(&empty, &lang_only),
            RerunPlan::OcrAndTranslate
        );
    }

    #[test]
    fn ocr_only_job_finishes_without_translation() {
        let mut state = PanelViewState::from_model(&model("", None));
        let job = PanelJob::ocr_only(
            PathBuf::from("/tmp/x.png"),
            "rapidocr_py".into(),
            "google".into(),
            "zh-CN".into(),
        );
        assert_eq!(job.plan, RerunPlan::OcrOnly);
        state.begin_job(job.plan);
        assert_eq!(state.phase, PanelPhase::Recognizing);
        state.apply(PanelUpdate::OcrOnlyReady {
            original: "hello".into(),
        });
        assert_eq!(state.phase, PanelPhase::Idle);
        assert_eq!(state.original, "hello");
        assert!(state.translation.is_none());
        assert!(!state.is_busy());
        assert!(state.can_copy_original());
        assert!(!state.can_copy_translation());
    }

    struct StubRunner;

    impl PanelJobRunner for StubRunner {
        fn run(&self, job: PanelJob, updates: &PanelUpdateSender) {
            if job.plan == RerunPlan::TranslateOnly {
                updates.send(PanelUpdate::Started {
                    stage: PanelStage::Translate,
                });
                let original = job.original.unwrap_or_default();
                updates.send(PanelUpdate::TranslationReady {
                    translation: format!("[{}] {}", job.target_lang, original),
                });
                return;
            }
            updates.send(PanelUpdate::Started {
                stage: PanelStage::Ocr,
            });
            updates.send(PanelUpdate::OcrReady {
                original: "hello".into(),
            });
            updates.send(PanelUpdate::Started {
                stage: PanelStage::Translate,
            });
            updates.send(PanelUpdate::TranslationReady {
                translation: format!("[{}] hello", job.target_lang),
            });
        }
    }

    #[test]
    fn thread_worker_runs_job_in_background_and_emits_updates() {
        let (tx, rx) = panel_update_channel();
        let worker = ThreadPanelWorker::new(Arc::new(StubRunner), tx);
        worker.start(PanelJob::ocr_and_translate(
            PathBuf::from("/tmp/x.png"),
            "rapidocr_py".into(),
            "google".into(),
            "zh-CN".into(),
        ));
        let timeout = Duration::from_secs(2);
        let mut state = PanelViewState::from_model(&model("", None));
        let expected = [
            PanelUpdate::Started {
                stage: PanelStage::Ocr,
            },
            PanelUpdate::OcrReady {
                original: "hello".into(),
            },
            PanelUpdate::Started {
                stage: PanelStage::Translate,
            },
            PanelUpdate::TranslationReady {
                translation: "[zh-CN] hello".into(),
            },
        ];
        for update in expected {
            let received = rx.recv_timeout(timeout).unwrap();
            assert_eq!(received, update);
            state.apply(received);
        }
        assert_eq!(state.phase, PanelPhase::Idle);
        assert_eq!(state.translation.as_deref(), Some("[zh-CN] hello"));

        worker.start(PanelJob::translate_only(
            PathBuf::from("/tmp/x.png"),
            "hello".into(),
            "rapidocr_py".into(),
            "llm".into(),
            "ja".into(),
        ));
        let first = rx.recv_timeout(timeout).unwrap();
        assert_eq!(
            first,
            PanelUpdate::Started {
                stage: PanelStage::Translate
            }
        );
        let second = rx.recv_timeout(timeout).unwrap();
        assert_eq!(
            second,
            PanelUpdate::TranslationReady {
                translation: "[ja] hello".into()
            }
        );
        assert!(matches!(
            rx.recv_timeout(Duration::from_millis(50)),
            Err(RecvTimeoutError::Timeout)
        ));
    }
}
