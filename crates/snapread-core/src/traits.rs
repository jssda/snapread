use crate::model::{
    Capabilities, CaptureOutput, CaptureRequest, OcrResult, PanelModel, PanelOutcome,
    TranslateRequest, Translation,
};
use crate::panel::{PanelUpdate, PanelWorker};
use crate::Result;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::Arc;

pub trait CaptureBackend: Send + Sync {
    fn name(&self) -> &str;
    fn probe(&self) -> Capabilities;
    fn capture(&self, req: &CaptureRequest) -> Result<CaptureOutput>;
}

pub trait AnnotateBackend: Send + Sync {
    fn name(&self) -> &str;
    fn annotate(&self, img: &Path) -> Result<PathBuf>;
}

pub trait OcrEngine: Send + Sync {
    fn name(&self) -> &str;
    fn recognize(&self, img: &Path) -> Result<OcrResult>;

    fn recognize_with_translation(
        &self,
        img: &Path,
        target_lang: &str,
    ) -> Result<Option<(OcrResult, Translation)>> {
        let _ = (img, target_lang);
        Ok(None)
    }
}

pub trait TranslateEngine: Send + Sync {
    fn name(&self) -> &str;
    fn translate(&self, req: &TranslateRequest) -> Result<Translation>;
}

pub trait Panel: Send + Sync {
    fn name(&self) -> &str;
    fn show(&self, model: &PanelModel) -> Result<PanelOutcome>;

    fn show_live(
        &self,
        model: &PanelModel,
        image: &Path,
        updates: Receiver<PanelUpdate>,
        worker: Arc<dyn PanelWorker>,
    ) -> Result<PanelOutcome> {
        let _ = (image, updates, worker);
        self.show(model)
    }
}
