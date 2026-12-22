use clap::{Args, Parser, Subcommand};
use snapread_adapters::annotate::{
    external_command_available, BuiltinAnnotate, ExternalAnnotate, DEFAULT_ANNOTATE_TIMEOUT_MS,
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
use snapread_core::config::{self, is_supported_target_lang, Config, TranslateEngineKind};
use snapread_core::i18n::{tr, Lang};
use snapread_core::model::{Capabilities, CaptureMode, CaptureRequest, TranslateRequest};
use snapread_core::pipeline::{run_pipeline, PipelineRequest};
use snapread_core::resolve::{
    resolve_annotate, resolve_capture, resolve_ocr, resolve_translate, AnnotateChoice,
    CaptureAvailability, CaptureKind, OcrChoice, TranslateChoice,
};
use snapread_core::traits::{AnnotateBackend, CaptureBackend, OcrEngine, TranslateEngine};
use snapread_core::{ExitCode, Result, SnapreadError};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Parser)]
#[command(
    name = "snapread",
    version,
    about = "拾字：截图 -> 标注 -> OCR -> 翻译"
)]
struct Cli {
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

    let result = match cli.command {
        Command::Capture(args) => cmd_capture(args, &config, lang),
        Command::Ocr(args) => cmd_ocr(args, &config),
        Command::Translate(args) => cmd_translate(args, &config),
        Command::Annotate(args) => cmd_annotate(args, &config),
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

fn build_ocr_engine(config: &Config) -> Result<(Box<dyn OcrEngine>, OcrChoice)> {
    let rapid = RapidOcrEngine::new(&config.ocr);
    let rapid_available = rapid.is_available();
    let choice = resolve_ocr(
        config.ocr.engine,
        &config.ocr.order,
        rapid_available,
        llm_configured(&config.ocr.llm),
    )?;
    let engine: Box<dyn OcrEngine> = match choice {
        OcrChoice::RapidOcrPy => Box::new(rapid),
        OcrChoice::Llm => Box::new(LlmOcrEngine::new(config.ocr.llm.clone())),
    };
    Ok((engine, choice))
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

fn cmd_capture(args: CaptureArgs, config: &Config, lang: Lang) -> Result<ExitCode> {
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
    let annotate_choice = resolve_annotate(
        config.annotate.backend,
        &config.annotate.order,
        host_available,
        external_available,
    )?;
    let annotate_backend: Option<Box<dyn AnnotateBackend>> = match annotate_choice {
        AnnotateChoice::Host => None,
        AnnotateChoice::External => Some(Box::new(ExternalAnnotate::new(
            config.annotate.external_command.clone(),
            DEFAULT_ANNOTATE_TIMEOUT_MS,
        ))),
        AnnotateChoice::Builtin => Some(Box::new(BuiltinAnnotate)),
        AnnotateChoice::None => None,
    };

    let out_dir = args.out_dir.unwrap_or_else(default_capture_dir);
    let filename = format!("capture-{}.png", now_millis());
    let capture_request = CaptureRequest {
        mode,
        dir: out_dir,
        filename,
        annotate: matches!(annotate_choice, AnnotateChoice::Host),
    };

    let (ocr_engine, ocr_choice) = build_ocr_engine(config)?;
    let translate_choice = resolve_translate(
        config.translate.engine,
        matches!(ocr_choice, OcrChoice::Llm),
    );
    let translator = build_translate_engine(config, translate_choice);
    let combined_translate = config.translate.engine == TranslateEngineKind::Inherit
        && matches!(ocr_choice, OcrChoice::Llm);

    let output = run_pipeline(&PipelineRequest {
        capture: capture_backend.as_ref(),
        capture_request,
        annotate: annotate_backend.as_deref(),
        ocr: ocr_engine.as_ref(),
        translate: Some(translator.as_ref()),
        combined_translate,
        target_lang,
    })?;

    if args.json {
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

fn cmd_annotate(args: AnnotateArgs, config: &Config) -> Result<ExitCode> {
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
            let backend = BuiltinAnnotate;
            let result = backend.annotate(&args.input)?;
            println!("{}", result.display());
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
