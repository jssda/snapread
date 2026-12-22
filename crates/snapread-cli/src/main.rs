use clap::{Args, Parser, Subcommand};
use snapread_adapters::annotate::{
    external_command_available, ExternalAnnotate, DEFAULT_ANNOTATE_TIMEOUT_MS,
};
use snapread_adapters::capture_dms::{DmsCapture, DEFAULT_CAPTURE_TIMEOUT_MS};
use snapread_adapters::capture_grim::GrimCapture;
use snapread_adapters::capture_portal::PortalCapture;
use snapread_adapters::capture_x11::X11Capture;
use snapread_adapters::http::api_key_env_present;
use snapread_adapters::ocr_llm::LlmOcrEngine;
use snapread_adapters::ocr_rapidocr_py::RapidOcrEngine;
use snapread_adapters::runner::program_exists;
use snapread_adapters::translate_google::GoogleTranslate;
use snapread_adapters::translate_llm::LlmTranslate;
use snapread_annotate::{run_overlay, OverlayAction};
use snapread_core::config::{
    self, is_supported_target_lang, target_lang_options, Config, PanelBackend, TranslateEngineKind,
};
use snapread_core::i18n::{tr, Lang};
use snapread_core::model::{
    Capabilities, CaptureMode, CaptureOutput, CaptureRequest, PanelModel, TranslateRequest,
};
use snapread_core::panel::{
    panel_update_channel, PanelJob, PanelJobRunner, PanelStage, PanelUpdate, PanelUpdateSender,
    PanelWorker, RerunPlan, ThreadPanelWorker,
};
use snapread_core::pipeline::{run_capture, run_ocr_translate, PipelineOutput};
use snapread_core::resolve::{
    resolve_annotate, resolve_capture, resolve_ocr, resolve_translate, AnnotateChoice,
    CaptureAvailability, CaptureKind, OcrChoice, TranslateChoice,
};
use snapread_core::traits::{AnnotateBackend, CaptureBackend, OcrEngine, Panel, TranslateEngine};
use snapread_core::{ExitCode, Result, SnapreadError};
use snapread_panel::{resolve_backend, GtkPanel, ResolvedPanelBackend};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Parser)]
#[command(
    name = "snapread",
    version,
    about = "snapread：截图 -> 标注 -> OCR -> 翻译"
)]
struct Cli {
    /// 不弹出结果面板，按 M1 输出到 stdout
    #[arg(long, global = true)]
    no_panel: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 完整流水线：截图 -> 标注 -> OCR -> 翻译
    Capture(CaptureArgs),
    /// 只做 OCR
    Ocr(OcrArgs),
    /// 只做翻译
    Translate(TranslateArgs),
    /// 走当前标注后端
    Annotate(AnnotateArgs),
    /// 打印探测结果与依赖状态
    Doctor,
    /// 配置定位与校验
    Config(ConfigArgs),
    /// 无界面自检
    Selftest(SelftestArgs),
}

#[derive(Args)]
struct CaptureArgs {
    /// region|window|full|all|draw|last|scroll
    #[arg(default_value = "region")]
    mode: String,
    #[arg(long)]
    json: bool,
    #[arg(long = "to")]
    to: Option<String>,
    #[arg(long)]
    out_dir: Option<PathBuf>,
}

#[derive(Args)]
struct OcrArgs {
    #[arg(long)]
    json: bool,
    image: PathBuf,
}

#[derive(Args)]
struct TranslateArgs {
    #[arg(long)]
    json: bool,
    #[arg(long = "to")]
    to: Option<String>,
    text: Option<String>,
}

#[derive(Args)]
struct AnnotateArgs {
    input: PathBuf,
    output: PathBuf,
}

#[derive(Args)]
struct ConfigArgs {
    #[command(subcommand)]
    action: ConfigAction,
}

#[derive(Subcommand)]
enum ConfigAction {
    /// 打印配置文件路径
    Path,
    /// 校验配置文件
    Validate,
}

#[derive(Args)]
struct SelftestArgs {
    image: Option<PathBuf>,
}

fn main() {
    let cli = Cli::parse();
    let code = run(cli);
    std::process::exit(code.code());
}

fn run(cli: Cli) -> ExitCode {
    let env_lang = std::env::var("LANG").ok();
    if let Command::Config(ConfigArgs {
        action: ConfigAction::Path,
    }) = &cli.command
    {
        println!("{}", config::env_config_path().display());
        return ExitCode::Success;
    }

    let config_path = config::env_config_path();
    let config = match config::load_from_path(&config_path) {
        Ok(config) => config,
        Err(err) => {
            let lang = Lang::detect("", env_lang.as_deref());
            if matches!(
                cli.command,
                Command::Config(ConfigArgs {
                    action: ConfigAction::Validate
                })
            ) {
                eprintln!(
                    "{}: {}: {}",
                    tr(lang, "config.invalid"),
                    config_path.display(),
                    err
                );
            } else {
                eprintln!("{}: {}", tr(lang, "error.prefix"), err);
            }
            return err.exit_code();
        }
    };
    let lang = Lang::detect(&config.general.lang, env_lang.as_deref());
    let no_panel = cli.no_panel || env_flag("SNAPREAD_NO_PANEL");

    let result = match cli.command {
        Command::Capture(args) => cmd_capture(args, &config, lang, no_panel),
        Command::Ocr(args) => cmd_ocr(args, &config),
        Command::Translate(args) => cmd_translate(args, &config),
        Command::Annotate(args) => cmd_annotate(args, &config, lang),
        Command::Doctor => Ok(cmd_doctor(&config, lang)),
        Command::Config(ConfigArgs { action }) => match action {
            ConfigAction::Path => unreachable!("config path 已提前处理"),
            ConfigAction::Validate => cmd_config_validate(&config_path, &config, lang),
        },
        Command::Selftest(args) => cmd_selftest(args, &config, lang),
    };

    match result {
        Ok(code) => code,
        Err(err) => {
            eprintln!("{}: {}", tr(lang, "error.prefix"), err);
            err.exit_code()
        }
    }
}

fn default_capture_dir() -> PathBuf {
    if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR") {
        if !runtime.trim().is_empty() {
            return PathBuf::from(runtime).join("snapread");
        }
    }
    std::env::temp_dir().join("snapread")
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}

fn llm_configured(config: &snapread_core::config::LlmConfig) -> bool {
    !config.base_url.trim().is_empty()
        && !config.model.trim().is_empty()
        && !config.endpoint.trim().is_empty()
        && api_key_env_present(config)
}

fn env_flag(name: &str) -> bool {
    std::env::var(name)
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}

fn build_ocr_engine_for(config: &Config, choice: OcrChoice) -> Box<dyn OcrEngine> {
    match choice {
        OcrChoice::RapidOcrPy => Box::new(RapidOcrEngine::new(&config.ocr)),
        OcrChoice::Llm => Box::new(LlmOcrEngine::new(config.ocr.llm.clone())),
    }
}

fn build_ocr_engine(config: &Config) -> Result<(Box<dyn OcrEngine>, OcrChoice)> {
    let choice = resolve_ocr_choice(config)?;
    Ok((build_ocr_engine_for(config, choice), choice))
}

fn resolve_ocr_choice(config: &Config) -> Result<OcrChoice> {
    let rapid = RapidOcrEngine::new(&config.ocr);
    let rapid_available = rapid.is_available();
    resolve_ocr(
        config.ocr.engine,
        &config.ocr.order,
        rapid_available,
        llm_configured(&config.ocr.llm),
    )
}

fn build_translate_engine(config: &Config, choice: TranslateChoice) -> Box<dyn TranslateEngine> {
    match choice {
        TranslateChoice::Google => Box::new(GoogleTranslate::new(config.translate.google.clone())),
        TranslateChoice::Llm => Box::new(LlmTranslate::new(config.translate_llm_config())),
    }
}

struct CaptureProbes {
    dms: Capabilities,
    portal: Capabilities,
    grim: Capabilities,
    x11: Capabilities,
}

impl CaptureProbes {
    fn availability(&self) -> CaptureAvailability {
        CaptureAvailability {
            dms: self.dms.available,
            portal: self.portal.available,
            grim: self.grim.available,
            x11: self.x11.available,
        }
    }

    fn caps_for(&self, kind: CaptureKind) -> Capabilities {
        match kind {
            CaptureKind::Dms => self.dms,
            CaptureKind::Portal => self.portal,
            CaptureKind::Grim => self.grim,
            CaptureKind::X11 => self.x11,
        }
    }
}

fn parse_ocr_choice(value: &str) -> Option<OcrChoice> {
    match value {
        "rapidocr_py" => Some(OcrChoice::RapidOcrPy),
        "llm" => Some(OcrChoice::Llm),
        _ => None,
    }
}

fn parse_translate_choice(value: &str) -> Option<TranslateChoice> {
    match value {
        "google" => Some(TranslateChoice::Google),
        "llm" => Some(TranslateChoice::Llm),
        _ => None,
    }
}

fn available_ocr_engines(current: OcrChoice) -> Vec<String> {
    let mut engines = vec!["rapidocr_py".to_string(), "llm".to_string()];
    if !engines.iter().any(|engine| engine == current.as_str()) {
        engines.push(current.as_str().to_string());
    }
    engines
}

fn available_translate_engines(current: TranslateChoice) -> Vec<String> {
    let mut engines = vec!["google".to_string(), "llm".to_string()];
    if !engines.iter().any(|engine| engine == current.as_str()) {
        engines.push(current.as_str().to_string());
    }
    engines
}

fn build_panel_model(
    original: String,
    translation: Option<String>,
    ocr_engine: &str,
    translate_engine: &str,
    target_lang: &str,
    error: Option<String>,
    config: &Config,
) -> PanelModel {
    PanelModel {
        original,
        translation,
        ocr_engine: ocr_engine.to_string(),
        translate_engine: translate_engine.to_string(),
        target_lang: target_lang.to_string(),
        available_ocr_engines: available_ocr_engines(
            parse_ocr_choice(ocr_engine).unwrap_or(OcrChoice::RapidOcrPy),
        ),
        available_translate_engines: available_translate_engines(
            parse_translate_choice(translate_engine).unwrap_or(TranslateChoice::Google),
        ),
        target_langs: target_lang_options(),
        error,
        copy_mode: config.panel.copy_mode,
    }
}

fn resolve_panel_for_config(backend: PanelBackend) -> Result<ResolvedPanelBackend> {
    let env = snapread_panel::PanelEnv::detect();
    resolve_backend(backend, &env)
}

struct CliPanelJobRunner {
    config: Config,
    final_failed: Arc<AtomicBool>,
}

impl PanelJobRunner for CliPanelJobRunner {
    fn run(&self, job: PanelJob, updates: &PanelUpdateSender) {
        match job.plan {
            RerunPlan::OcrOnly => {
                let Some(ocr_choice) = parse_ocr_choice(&job.ocr_engine) else {
                    updates.send(PanelUpdate::Failed {
                        stage: PanelStage::Ocr,
                        error: format!("未知 OCR 引擎: {}", job.ocr_engine),
                    });
                    self.final_failed.store(true, Ordering::SeqCst);
                    return;
                };
                self.run_ocr_only(&job, ocr_choice, updates);
            }
            RerunPlan::TranslateOnly | RerunPlan::OcrAndTranslate => {
                let Some(translate_choice) = parse_translate_choice(&job.translate_engine) else {
                    updates.send(PanelUpdate::Failed {
                        stage: PanelStage::Translate,
                        error: format!("未知翻译引擎: {}", job.translate_engine),
                    });
                    self.final_failed.store(true, Ordering::SeqCst);
                    return;
                };
                if !is_supported_target_lang(&job.target_lang) {
                    updates.send(PanelUpdate::Failed {
                        stage: PanelStage::Translate,
                        error: format!("不支持的目标语言 {}", job.target_lang),
                    });
                    self.final_failed.store(true, Ordering::SeqCst);
                    return;
                }
                match job.plan {
                    RerunPlan::TranslateOnly => {
                        self.run_translate_only(&job, translate_choice, updates);
                    }
                    RerunPlan::OcrAndTranslate => {
                        let Some(ocr_choice) = parse_ocr_choice(&job.ocr_engine) else {
                            updates.send(PanelUpdate::Failed {
                                stage: PanelStage::Ocr,
                                error: format!("未知 OCR 引擎: {}", job.ocr_engine),
                            });
                            self.final_failed.store(true, Ordering::SeqCst);
                            return;
                        };
                        self.run_ocr_and_translate(&job, ocr_choice, translate_choice, updates);
                    }
                    RerunPlan::OcrOnly => unreachable!("OcrOnly 已在外层分支处理"),
                }
            }
        }
    }
}

impl CliPanelJobRunner {
    fn run_ocr_only(&self, job: &PanelJob, ocr_choice: OcrChoice, updates: &PanelUpdateSender) {
        updates.send(PanelUpdate::Started {
            stage: PanelStage::Ocr,
        });
        let ocr = build_ocr_engine_for(&self.config, ocr_choice);
        match ocr.recognize(&job.image) {
            Ok(result) => {
                updates.send(PanelUpdate::OcrOnlyReady {
                    original: result.text,
                });
                self.final_failed.store(false, Ordering::SeqCst);
            }
            Err(err) => {
                updates.send(PanelUpdate::Failed {
                    stage: PanelStage::Ocr,
                    error: err.message(),
                });
                self.final_failed.store(true, Ordering::SeqCst);
            }
        }
    }

    fn run_translate_only(
        &self,
        job: &PanelJob,
        translate_choice: TranslateChoice,
        updates: &PanelUpdateSender,
    ) {
        let original = job.original.clone().unwrap_or_default();
        if original.trim().is_empty() {
            updates.send(PanelUpdate::Failed {
                stage: PanelStage::Translate,
                error: snapread_core::pipeline::empty_text_error().message(),
            });
            self.final_failed.store(true, Ordering::SeqCst);
            return;
        }
        updates.send(PanelUpdate::Started {
            stage: PanelStage::Translate,
        });
        let translator = build_translate_engine(&self.config, translate_choice);
        let request = TranslateRequest {
            text: original,
            target_lang: job.target_lang.clone(),
        };
        match translator.translate(&request) {
            Ok(translation) => {
                updates.send(PanelUpdate::TranslationReady {
                    translation: translation.translation,
                });
                self.final_failed.store(false, Ordering::SeqCst);
            }
            Err(err) => {
                updates.send(PanelUpdate::Failed {
                    stage: PanelStage::Translate,
                    error: err.message(),
                });
                self.final_failed.store(true, Ordering::SeqCst);
            }
        }
    }

    fn run_ocr_and_translate(
        &self,
        job: &PanelJob,
        ocr_choice: OcrChoice,
        translate_choice: TranslateChoice,
        updates: &PanelUpdateSender,
    ) {
        updates.send(PanelUpdate::Started {
            stage: PanelStage::Ocr,
        });
        let ocr = build_ocr_engine_for(&self.config, ocr_choice);
        let translator = build_translate_engine(&self.config, translate_choice);
        let combined = self.config.translate.engine == TranslateEngineKind::Inherit
            && matches!(ocr_choice, OcrChoice::Llm)
            && matches!(translate_choice, TranslateChoice::Llm);
        if combined {
            match ocr.recognize_with_translation(&job.image, &job.target_lang) {
                Ok(Some((ocr_result, translation))) => {
                    updates.send(PanelUpdate::OcrReady {
                        original: ocr_result.text,
                    });
                    updates.send(PanelUpdate::Started {
                        stage: PanelStage::Translate,
                    });
                    updates.send(PanelUpdate::TranslationReady {
                        translation: translation.translation,
                    });
                    self.final_failed.store(false, Ordering::SeqCst);
                    return;
                }
                Ok(None) => {}
                Err(err) => {
                    updates.send(PanelUpdate::Failed {
                        stage: PanelStage::Ocr,
                        error: err.message(),
                    });
                    self.final_failed.store(true, Ordering::SeqCst);
                    return;
                }
            }
        }
        let ocr_result = match ocr.recognize(&job.image) {
            Ok(result) => result,
            Err(err) => {
                updates.send(PanelUpdate::Failed {
                    stage: PanelStage::Ocr,
                    error: err.message(),
                });
                self.final_failed.store(true, Ordering::SeqCst);
                return;
            }
        };
        updates.send(PanelUpdate::OcrReady {
            original: ocr_result.text.clone(),
        });
        updates.send(PanelUpdate::Started {
            stage: PanelStage::Translate,
        });
        let request = TranslateRequest {
            text: ocr_result.text,
            target_lang: job.target_lang.clone(),
        };
        match translator.translate(&request) {
            Ok(translation) => {
                updates.send(PanelUpdate::TranslationReady {
                    translation: translation.translation,
                });
                self.final_failed.store(false, Ordering::SeqCst);
            }
            Err(err) => {
                updates.send(PanelUpdate::Failed {
                    stage: PanelStage::Translate,
                    error: err.message(),
                });
                self.final_failed.store(true, Ordering::SeqCst);
            }
        }
    }
}

fn print_capture_output(output: &PipelineOutput, json: bool, lang: Lang) -> Result<()> {
    if json {
        let value = serde_json::json!({
            "capture": {
                "path": output.capture.path,
                "annotated": output.capture.annotated,
            },
            "ocr": output.ocr,
            "translation": output.translation,
            "translation_error": output.translation_error,
            "total_ms": output.total_ms,
        });
        let text = serde_json::to_string(&value)
            .map_err(|err| SnapreadError::Parse(format!("输出 JSON 失败: {err}")))?;
        println!("{text}");
    } else {
        let annotated_suffix = if output.capture.annotated {
            format!(" ({})", tr(lang, "capture.annotated"))
        } else {
            String::new()
        };
        println!(
            "{}: {}{}",
            tr(lang, "capture.saved"),
            output.capture.path.display(),
            annotated_suffix
        );
        println!("{}:\n{}", tr(lang, "pipeline.original"), output.ocr.text);
        match (&output.translation, &output.translation_error) {
            (Some(translation), _) => {
                println!(
                    "{}:\n{}",
                    tr(lang, "pipeline.translation"),
                    translation.translation
                );
            }
            (None, Some(err)) => {
                eprintln!("{}: {}", tr(lang, "pipeline.translation_failed"), err);
            }
            (None, None) => {}
        }
    }
    Ok(())
}

fn run_builtin_capture(
    capture: &dyn CaptureBackend,
    out_dir: &Path,
    filename: &str,
    lang: Lang,
) -> Result<(CaptureOutput, OverlayAction)> {
    let stamp = now_millis();
    std::fs::create_dir_all(out_dir).map_err(|err| {
        SnapreadError::io(format!("创建截图目录失败: {}", out_dir.display()), err)
    })?;
    let temp_dir = out_dir.join(format!(".snapread-overlay-{stamp}-{}", std::process::id()));
    std::fs::create_dir_all(&temp_dir).map_err(|err| {
        SnapreadError::io(format!("创建临时目录失败: {}", temp_dir.display()), err)
    })?;
    let request = CaptureRequest {
        mode: CaptureMode::Full,
        dir: temp_dir.clone(),
        filename: "full.png".into(),
        annotate: false,
    };
    let full = match capture.capture(&request) {
        Ok(output) => output,
        Err(err) => {
            let _ = std::fs::remove_dir_all(&temp_dir);
            return Err(err);
        }
    };
    let output_path = out_dir.join(filename);
    let action_path = temp_dir.join("action.txt");
    let result = run_overlay(&full.path, &output_path, &action_path, lang.code());
    let _ = std::fs::remove_dir_all(&temp_dir);
    let action = result?;
    match action {
        OverlayAction::Canceled => Err(SnapreadError::Canceled("标注覆盖层已取消".into())),
        _ => Ok((
            CaptureOutput {
                path: output_path,
                annotated: true,
            },
            action,
        )),
    }
}

fn cmd_capture(args: CaptureArgs, config: &Config, lang: Lang, no_panel: bool) -> Result<ExitCode> {
    let mode = CaptureMode::parse(&args.mode)?;
    let target_lang = args
        .to
        .clone()
        .unwrap_or_else(|| config.translate.target_lang.clone());
    if !is_supported_target_lang(&target_lang) {
        return Err(SnapreadError::Config(format!(
            "不支持的目标语言 {target_lang}"
        )));
    }

    let dms_backend = DmsCapture::new(DEFAULT_CAPTURE_TIMEOUT_MS);
    let portal_backend = PortalCapture::new(DEFAULT_CAPTURE_TIMEOUT_MS);
    let grim_backend = GrimCapture::new(DEFAULT_CAPTURE_TIMEOUT_MS);
    let x11_backend = X11Capture::new(DEFAULT_CAPTURE_TIMEOUT_MS);
    let probes = CaptureProbes {
        dms: dms_backend.probe(),
        portal: portal_backend.probe(),
        grim: grim_backend.probe(),
        x11: x11_backend.probe(),
    };
    let capture_kind = resolve_capture(config.capture.backend, probes.availability())?;
    let selected_caps = probes.caps_for(capture_kind);
    let capture_backend: Box<dyn CaptureBackend> = match capture_kind {
        CaptureKind::Dms => Box::new(dms_backend),
        CaptureKind::Portal => Box::new(portal_backend),
        CaptureKind::Grim => Box::new(grim_backend),
        CaptureKind::X11 => Box::new(x11_backend),
    };

    let host_available = selected_caps.available
        && selected_caps.host_annotate
        && matches!(mode, CaptureMode::Region | CaptureMode::Draw);
    let external_available = external_command_available(&config.annotate.external_command);
    let mut annotate_choice = resolve_annotate(
        config.annotate.backend,
        &config.annotate.order,
        host_available,
        external_available,
    )?;
    // builtin 覆盖层只用于交互式 region/draw, 其他模式保持非交互抓图。
    if annotate_choice == AnnotateChoice::Builtin
        && !matches!(mode, CaptureMode::Region | CaptureMode::Draw)
    {
        annotate_choice = AnnotateChoice::None;
    }
    let annotate_backend: Option<Box<dyn AnnotateBackend>> = match annotate_choice {
        AnnotateChoice::Host | AnnotateChoice::Builtin => None,
        AnnotateChoice::External => Some(Box::new(ExternalAnnotate::new(
            config.annotate.external_command.clone(),
            DEFAULT_ANNOTATE_TIMEOUT_MS,
        ))),
        AnnotateChoice::None => None,
    };

    let out_dir = args.out_dir.unwrap_or_else(default_capture_dir);
    let filename = format!("capture-{}.png", now_millis());

    let use_panel = !(args.json || no_panel);
    let resolved_panel = if use_panel {
        match resolve_panel_for_config(config.panel.backend)? {
            ResolvedPanelBackend::None => None,
            backend => Some(backend),
        }
    } else {
        None
    };

    let (ocr_choice, ocr_engine, translate_choice) = if resolved_panel.is_some() {
        let ocr_choice = resolve_ocr_choice(config)?;
        let translate_choice = resolve_translate(
            config.translate.engine,
            matches!(ocr_choice, OcrChoice::Llm),
        );
        (ocr_choice, None, translate_choice)
    } else {
        let (engine, ocr_choice) = build_ocr_engine(config)?;
        let translate_choice = resolve_translate(
            config.translate.engine,
            matches!(ocr_choice, OcrChoice::Llm),
        );
        (ocr_choice, Some(engine), translate_choice)
    };

    let pipeline_started = std::time::Instant::now();
    let (capture, action) = if annotate_choice == AnnotateChoice::Builtin {
        run_builtin_capture(capture_backend.as_ref(), &out_dir, &filename, lang)?
    } else {
        let capture_request = CaptureRequest {
            mode,
            dir: out_dir,
            filename,
            annotate: matches!(annotate_choice, AnnotateChoice::Host),
        };
        let capture = run_capture(
            capture_backend.as_ref(),
            capture_request,
            annotate_backend.as_deref(),
        )?;
        (capture, OverlayAction::OcrAndTranslate)
    };
    let should_translate = action.should_translate();

    if resolved_panel.is_some() {
        let model = build_panel_model(
            String::new(),
            None,
            ocr_choice.as_str(),
            translate_choice.as_str(),
            &target_lang,
            None,
            config,
        );
        let final_failed = Arc::new(AtomicBool::new(false));
        let runner = Arc::new(CliPanelJobRunner {
            config: config.clone(),
            final_failed: final_failed.clone(),
        });
        let (update_tx, update_rx) = panel_update_channel();
        let worker: Arc<dyn PanelWorker> = Arc::new(ThreadPanelWorker::new(runner, update_tx));
        let job = if should_translate {
            PanelJob::ocr_and_translate(
                capture.path.clone(),
                ocr_choice.as_str().to_string(),
                translate_choice.as_str().to_string(),
                target_lang.clone(),
            )
        } else {
            PanelJob::ocr_only(
                capture.path.clone(),
                ocr_choice.as_str().to_string(),
                translate_choice.as_str().to_string(),
                target_lang.clone(),
            )
        };
        worker.start(job);
        let panel = GtkPanel::new(&config.panel, lang);
        let panel_result = panel.show_live(&model, &capture.path, update_rx, worker);
        match panel_result {
            Ok(_) => {
                return Ok(if final_failed.load(Ordering::SeqCst) {
                    ExitCode::Failure
                } else {
                    ExitCode::Success
                });
            }
            Err(err) if config.panel.backend == PanelBackend::Auto => {
                eprintln!("{}: {} (panel fallback)", tr(lang, "error.prefix"), err);
                let started = std::time::Instant::now();
                let ocr_engine = build_ocr_engine_for(config, ocr_choice);
                let translator = build_translate_engine(config, translate_choice);
                let combined = should_translate
                    && config.translate.engine == TranslateEngineKind::Inherit
                    && matches!(ocr_choice, OcrChoice::Llm)
                    && matches!(translate_choice, TranslateChoice::Llm);
                let out = run_ocr_translate(
                    &capture.path,
                    ocr_engine.as_ref(),
                    if should_translate {
                        Some(translator.as_ref())
                    } else {
                        None
                    },
                    combined,
                    &target_lang,
                )?;
                let output = PipelineOutput {
                    capture,
                    ocr: out.ocr,
                    translation: out.translation,
                    translation_error: out.translation_error,
                    total_ms: started.elapsed().as_millis() as u64,
                };
                print_capture_output(&output, args.json, lang)?;
                return Ok(if output.translation_error.is_some() {
                    ExitCode::Failure
                } else {
                    ExitCode::Success
                });
            }
            Err(err) => return Err(err),
        }
    }

    let ocr_engine = match ocr_engine {
        Some(engine) => engine,
        None => build_ocr_engine_for(config, ocr_choice),
    };
    let translator = build_translate_engine(config, translate_choice);
    let combined_translate = should_translate
        && config.translate.engine == TranslateEngineKind::Inherit
        && matches!(ocr_choice, OcrChoice::Llm);

    let out = run_ocr_translate(
        &capture.path,
        ocr_engine.as_ref(),
        if should_translate {
            Some(translator.as_ref())
        } else {
            None
        },
        combined_translate,
        &target_lang,
    )?;
    let output = PipelineOutput {
        capture,
        ocr: out.ocr,
        translation: out.translation,
        translation_error: out.translation_error,
        total_ms: pipeline_started.elapsed().as_millis() as u64,
    };

    print_capture_output(&output, args.json, lang)?;

    if output.translation_error.is_some() {
        return Ok(ExitCode::Failure);
    }
    Ok(ExitCode::Success)
}

fn cmd_ocr(args: OcrArgs, config: &Config) -> Result<ExitCode> {
    let (engine, _) = build_ocr_engine(config)?;
    let result = engine.recognize(&args.image)?;
    if args.json {
        let text = serde_json::to_string(&result)
            .map_err(|err| SnapreadError::Parse(format!("输出 JSON 失败: {err}")))?;
        println!("{text}");
    } else {
        println!("{}", result.text);
    }
    Ok(ExitCode::Success)
}

fn cmd_translate(args: TranslateArgs, config: &Config) -> Result<ExitCode> {
    let target_lang = args
        .to
        .unwrap_or_else(|| config.translate.target_lang.clone());
    if !is_supported_target_lang(&target_lang) {
        return Err(SnapreadError::Config(format!(
            "不支持的目标语言 {target_lang}"
        )));
    }
    let raw = match args.text {
        Some(text) if text != "-" => text,
        _ => {
            let mut buffer = String::new();
            std::io::stdin()
                .read_to_string(&mut buffer)
                .map_err(|err| SnapreadError::io("读取 stdin 失败", err))?;
            buffer
        }
    };
    let text = raw.trim().to_string();
    if text.is_empty() {
        return Err(SnapreadError::Backend("没有可翻译的文字".into()));
    }
    let choice = resolve_translate(config.translate.engine, false);
    let translator = build_translate_engine(config, choice);
    let result = translator.translate(&TranslateRequest { text, target_lang })?;
    if args.json {
        let text = serde_json::to_string(&result)
            .map_err(|err| SnapreadError::Parse(format!("输出 JSON 失败: {err}")))?;
        println!("{text}");
    } else {
        println!("{}", result.translation);
    }
    Ok(ExitCode::Success)
}

fn copy_file(input: &Path, output: &Path) -> Result<()> {
    if !input.is_file() {
        return Err(SnapreadError::Config(format!(
            "输入图片不存在: {}",
            input.display()
        )));
    }
    if input == output {
        return Ok(());
    }
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| {
                SnapreadError::io(format!("创建输出目录失败: {}", parent.display()), err)
            })?;
        }
    }
    std::fs::copy(input, output)
        .map_err(|err| SnapreadError::io(format!("复制文件失败: {}", output.display()), err))?;
    Ok(())
}

fn cmd_annotate(args: AnnotateArgs, config: &Config, lang: Lang) -> Result<ExitCode> {
    let external_available = external_command_available(&config.annotate.external_command);
    let choice = resolve_annotate(
        config.annotate.backend,
        &config.annotate.order,
        false,
        external_available,
    )?;
    match choice {
        AnnotateChoice::None => {
            copy_file(&args.input, &args.output)?;
            println!("{}", args.output.display());
        }
        AnnotateChoice::External => {
            let backend = ExternalAnnotate::with_output(
                config.annotate.external_command.clone(),
                DEFAULT_ANNOTATE_TIMEOUT_MS,
                args.output.clone(),
            );
            let result = backend.annotate(&args.input)?;
            println!("{}", result.display());
        }
        AnnotateChoice::Builtin => {
            if !args.input.is_file() {
                return Err(SnapreadError::Config(format!(
                    "输入图片不存在: {}",
                    args.input.display()
                )));
            }
            let stamp = now_millis();
            let parent = args
                .output
                .parent()
                .filter(|path| !path.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let temp_dir =
                parent.join(format!(".snapread-annotate-{stamp}-{}", std::process::id()));
            std::fs::create_dir_all(&temp_dir).map_err(|err| {
                SnapreadError::io(format!("创建临时目录失败: {}", temp_dir.display()), err)
            })?;
            let action_file = temp_dir.join("action.txt");
            let result = run_overlay(&args.input, &args.output, &action_file, lang.code());
            let _ = std::fs::remove_dir_all(&temp_dir);
            match result? {
                OverlayAction::Canceled => {
                    return Err(SnapreadError::Canceled("标注覆盖层已取消".into()));
                }
                _ => println!("{}", args.output.display()),
            }
        }
        AnnotateChoice::Host => {
            return Err(SnapreadError::Unavailable(
                "host 标注仅在 capture 阶段可用".into(),
            ));
        }
    }
    Ok(ExitCode::Success)
}

fn print_resolution(
    lang: Lang,
    label: &'static str,
    result: std::result::Result<&str, &SnapreadError>,
) {
    match result {
        Ok(value) => println!("{}: {}", tr(lang, label), value),
        Err(err) => println!(
            "{}: {} ({})",
            tr(lang, label),
            tr(lang, "doctor.unavailable"),
            err
        ),
    }
}

fn print_dep(lang: Lang, name: &str, path: Option<&PathBuf>) {
    match path {
        Some(path) => println!("  {name}: {} ({})", tr(lang, "dep.present"), path.display()),
        None => println!("  {name}: {}", tr(lang, "dep.missing")),
    }
}

fn print_candidate(lang: Lang, name: &str, caps: &Capabilities) {
    let status = tr(
        lang,
        if caps.available {
            "doctor.candidate_available"
        } else {
            "doctor.candidate_unavailable"
        },
    );
    println!(
        "  {name}: {status} (region={}, window={}, full={}, scroll={}, host_annotate={})",
        caps.region, caps.window, caps.full, caps.scroll, caps.host_annotate
    );
}

fn cmd_doctor(config: &Config, lang: Lang) -> ExitCode {
    println!("{} ({})", tr(lang, "doctor.title"), lang.code());
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "<unset>".into());
    let hyprsig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").unwrap_or_else(|_| "<unset>".into());
    println!("{}: {}", tr(lang, "doctor.desktop"), desktop);
    println!("{}: {}", tr(lang, "doctor.hyprsig"), hyprsig);

    let config_path = config::env_config_path();
    println!(
        "{}: {} ({})",
        tr(lang, "doctor.config_path"),
        config_path.display(),
        tr(
            lang,
            if config_path.is_file() {
                "doctor.config_exists"
            } else {
                "doctor.config_missing"
            }
        )
    );

    let dms_path = program_exists("dms");
    let grim_path = program_exists("grim");
    let slurp_path = program_exists("slurp");
    let hyprctl_path = program_exists("hyprctl");
    let maim_path = program_exists("maim");
    let scrot_path = program_exists("scrot");
    let gdbus_path = program_exists("gdbus");
    let rapid = RapidOcrEngine::new(&config.ocr);
    let python_path = rapid.python_path().to_path_buf();
    let helper_path = rapid.helper_path().to_path_buf();
    let python_available = rapid.python_available();
    let helper_available = helper_path.is_file();
    let external_available = external_command_available(&config.annotate.external_command);

    let dms_capture = DmsCapture::new(DEFAULT_CAPTURE_TIMEOUT_MS);
    let portal_capture = PortalCapture::new(DEFAULT_CAPTURE_TIMEOUT_MS);
    let grim_capture = GrimCapture::new(DEFAULT_CAPTURE_TIMEOUT_MS);
    let x11_capture = X11Capture::new(DEFAULT_CAPTURE_TIMEOUT_MS);
    let probes = CaptureProbes {
        dms: dms_capture.probe(),
        portal: portal_capture.probe(),
        grim: grim_capture.probe(),
        x11: x11_capture.probe(),
    };

    let capture_result = resolve_capture(config.capture.backend, probes.availability());
    let host_available = match &capture_result {
        Ok(kind) => {
            let caps = probes.caps_for(*kind);
            caps.available && caps.host_annotate
        }
        Err(_) => false,
    };
    let annotate_result = resolve_annotate(
        config.annotate.backend,
        &config.annotate.order,
        host_available,
        external_available,
    );
    let ocr_result = resolve_ocr(
        config.ocr.engine,
        &config.ocr.order,
        python_available && helper_available,
        llm_configured(&config.ocr.llm),
    );
    let ocr_is_llm = matches!(ocr_result, Ok(OcrChoice::Llm));
    let translate_choice = resolve_translate(config.translate.engine, ocr_is_llm);

    println!("{}:", tr(lang, "doctor.capture_candidates"));
    print_candidate(lang, "dms", &probes.dms);
    print_candidate(lang, "portal", &probes.portal);
    print_candidate(lang, "grim", &probes.grim);
    print_candidate(lang, "x11", &probes.x11);
    print_resolution(
        lang,
        "doctor.capture_selected",
        capture_result.as_ref().map(|v| v.as_str()),
    );
    print_resolution(
        lang,
        "doctor.annotate",
        annotate_result.as_ref().map(|v| v.as_str()),
    );
    print_resolution(lang, "doctor.ocr", ocr_result.as_ref().map(|v| v.as_str()));
    println!(
        "{}: {} (configured={})",
        tr(lang, "doctor.translate"),
        translate_choice.as_str(),
        config.translate.engine.as_str()
    );
    match resolve_panel_for_config(config.panel.backend) {
        Ok(resolved) => println!(
            "{}: {} (configured={})",
            tr(lang, "doctor.panel"),
            resolved.as_str(),
            config.panel.backend.as_str()
        ),
        Err(err) => println!(
            "{}: {} ({}) (configured={})",
            tr(lang, "doctor.panel"),
            tr(lang, "doctor.unavailable"),
            err,
            config.panel.backend.as_str()
        ),
    }

    println!("{}:", tr(lang, "doctor.deps"));
    print_dep(lang, "dms", dms_path.as_ref());
    print_dep(lang, "grim", grim_path.as_ref());
    print_dep(lang, "slurp", slurp_path.as_ref());
    print_dep(lang, "hyprctl", hyprctl_path.as_ref());
    print_dep(lang, "maim", maim_path.as_ref());
    print_dep(lang, "scrot", scrot_path.as_ref());
    print_dep(lang, "gdbus", gdbus_path.as_ref());
    println!(
        "  rapidocr python: {} ({})",
        python_path.display(),
        tr(
            lang,
            if python_available {
                "dep.present"
            } else {
                "dep.missing"
            }
        )
    );
    println!(
        "  ocr_helper: {} ({})",
        helper_path.display(),
        tr(
            lang,
            if helper_available {
                "dep.present"
            } else {
                "dep.missing"
            }
        )
    );
    println!(
        "  annotate external command: {}",
        tr(
            lang,
            if external_available {
                "dep.present"
            } else {
                "dep.missing"
            }
        )
    );
    ExitCode::Success
}

fn cmd_config_validate(path: &Path, config: &Config, lang: Lang) -> Result<ExitCode> {
    config.validate()?;
    println!("{}: {}", tr(lang, "config.path"), path.display());
    println!(
        "{}: {}",
        tr(lang, "doctor.config_path"),
        tr(
            lang,
            if path.is_file() {
                "doctor.config_exists"
            } else {
                "doctor.config_missing"
            }
        )
    );
    println!("{}", tr(lang, "config.ok"));
    Ok(ExitCode::Success)
}

fn cmd_selftest(args: SelftestArgs, config: &Config, lang: Lang) -> Result<ExitCode> {
    let Some(image) = args.image else {
        println!("{}", tr(lang, "selftest.skipped"));
        return Ok(ExitCode::Success);
    };
    if !image.is_file() {
        return Err(SnapreadError::Config(format!(
            "图片不存在: {}",
            image.display()
        )));
    }
    println!("{}: {}", tr(lang, "selftest.image"), image.display());
    let (engine, _) = build_ocr_engine(config)?;
    let result = engine.recognize(&image)?;
    println!(
        "{}: {} ({} ms)",
        tr(lang, "selftest.ocr_ok"),
        result.engine,
        result.ms
    );
    println!("{}", result.text);
    Ok(ExitCode::Success)
}

#[cfg(test)]
mod tests {
    use super::*;
    use snapread_core::config::CopyMode;

    #[test]
    fn panel_model_conversion_carries_choices_and_languages() {
        let config = Config::default();
        let model = build_panel_model(
            "hello".into(),
            Some("你好".into()),
            "rapidocr_py",
            "google",
            "zh-CN",
            None,
            &config,
        );
        assert_eq!(model.original, "hello");
        assert_eq!(model.translation.as_deref(), Some("你好"));
        assert_eq!(model.ocr_engine, "rapidocr_py");
        assert_eq!(model.translate_engine, "google");
        assert_eq!(model.target_lang, "zh-CN");
        assert_eq!(
            model.available_ocr_engines,
            vec!["rapidocr_py".to_string(), "llm".to_string()]
        );
        assert_eq!(
            model.available_translate_engines,
            vec!["google".to_string(), "llm".to_string()]
        );
        assert_eq!(model.target_langs.len(), 12);
        assert_eq!(model.target_langs[0].code, "zh-CN");
        assert_eq!(model.copy_mode, CopyMode::Both);
        assert!(model.error.is_none());
    }

    #[test]
    fn panel_job_runner_reports_failures_without_network() {
        let config = Config::default();
        let final_failed = Arc::new(AtomicBool::new(false));
        let runner = CliPanelJobRunner {
            config,
            final_failed: final_failed.clone(),
        };
        let (tx, rx) = panel_update_channel();
        let sender = PanelUpdateSender::new(tx);
        let timeout = std::time::Duration::from_secs(2);

        runner.run(
            PanelJob::ocr_and_translate(
                PathBuf::from("/tmp/snapread-test.png"),
                "bogus".into(),
                "google".into(),
                "zh-CN".into(),
            ),
            &sender,
        );
        let update = rx.recv_timeout(timeout).unwrap();
        assert_eq!(
            update,
            PanelUpdate::Failed {
                stage: PanelStage::Ocr,
                error: "未知 OCR 引擎: bogus".into(),
            }
        );
        assert!(final_failed.load(Ordering::SeqCst));

        final_failed.store(false, Ordering::SeqCst);
        runner.run(
            PanelJob::translate_only(
                PathBuf::from("/tmp/snapread-test.png"),
                "   ".into(),
                "rapidocr_py".into(),
                "google".into(),
                "zh-CN".into(),
            ),
            &sender,
        );
        let update = rx.recv_timeout(timeout).unwrap();
        assert!(matches!(
            update,
            PanelUpdate::Failed {
                stage: PanelStage::Translate,
                ..
            }
        ));
        assert!(final_failed.load(Ordering::SeqCst));

        final_failed.store(false, Ordering::SeqCst);
        runner.run(
            PanelJob::ocr_and_translate(
                PathBuf::from("/tmp/snapread-test.png"),
                "rapidocr_py".into(),
                "google".into(),
                "xx".into(),
            ),
            &sender,
        );
        let update = rx.recv_timeout(timeout).unwrap();
        assert!(matches!(
            update,
            PanelUpdate::Failed {
                stage: PanelStage::Translate,
                ..
            }
        ));
        assert!(final_failed.load(Ordering::SeqCst));

        final_failed.store(false, Ordering::SeqCst);
        runner.run(
            PanelJob::ocr_only(
                PathBuf::from("/tmp/snapread-test.png"),
                "bogus".into(),
                "google".into(),
                "zh-CN".into(),
            ),
            &sender,
        );
        let update = rx.recv_timeout(timeout).unwrap();
        assert_eq!(
            update,
            PanelUpdate::Failed {
                stage: PanelStage::Ocr,
                error: "未知 OCR 引擎: bogus".into(),
            }
        );
        assert!(final_failed.load(Ordering::SeqCst));
        assert_eq!(parse_ocr_choice("bogus"), None);
        assert_eq!(parse_translate_choice("bogus"), None);
    }

    #[test]
    fn overlay_action_decides_translation() {
        assert!(!OverlayAction::OcrOnly.should_translate());
        assert!(OverlayAction::OcrAndTranslate.should_translate());
        assert!(!OverlayAction::Canceled.should_translate());
    }
}
