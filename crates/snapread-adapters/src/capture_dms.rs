use crate::runner::{truncate_text, CommandRunner, RealRunner};
use snapread_core::model::{Capabilities, CaptureMode, CaptureOutput, CaptureRequest};
use snapread_core::process::CommandSpec;
use snapread_core::template::expand_template;
use snapread_core::traits::CaptureBackend;
use snapread_core::{Result, SnapreadError};
use std::path::Path;

pub const CAPTURE_TEMPLATE: &str =
    "dms screenshot {mode} --dir {dir} --filename {name} --no-notify --no-clipboard";
pub const DEFAULT_CAPTURE_TIMEOUT_MS: u64 = 120_000;
pub const DEFAULT_FILE_WAIT_MS: u64 = 2_000;

/// 等待输出文件出现（进程退出后文件可能稍晚落盘）。
pub fn wait_for_output(path: &Path, wait_ms: u64) -> bool {
    let started = std::time::Instant::now();
    loop {
        if file_ready(path) {
            return true;
        }
        if started.elapsed().as_millis() as u64 >= wait_ms {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn file_ready(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|meta| meta.is_file() && meta.len() > 0)
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverlayState {
    Active,
    Inactive,
    Unknown,
}

/// DMS 2.2 的 `dms screenshot draw` 由常驻 DMS shell 承载：CLI 只负责把请求交给守护进程就
/// 立即返回（退出码 0），遮罩（layer-shell namespace `dms:screenshot-markup`）由守护进程持有，
/// 用户在遮罩里确认后守护进程再调 `dms screenshot finish` 写文件。DMS 没有查询遮罩状态的 IPC
/// （`screenshot getSurfaces` 返回的是 popout 表面），这里用 `hyprctl layers -j` 看遮罩是否还在。
fn overlay_state(runner: &dyn CommandRunner) -> OverlayState {
    let spec = CommandSpec::new("hyprctl", vec!["layers".into(), "-j".into()], 2_000);
    let Ok(output) = runner.run(&spec) else {
        return OverlayState::Unknown;
    };
    if !output.success() {
        return OverlayState::Unknown;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&output.stdout) else {
        return OverlayState::Unknown;
    };
    let Some(monitors) = value.as_object() else {
        return OverlayState::Unknown;
    };
    let mut active = false;
    for monitor in monitors.values() {
        let Some(levels) = monitor.get("levels").and_then(|v| v.as_object()) else {
            continue;
        };
        for layers in levels.values().filter_map(|v| v.as_array()) {
            for layer in layers {
                if let Some(namespace) = layer.get("namespace").and_then(|v| v.as_str()) {
                    if namespace.contains("screenshot") || namespace.contains("markup") {
                        active = true;
                    }
                }
            }
        }
    }
    if active {
        OverlayState::Active
    } else {
        OverlayState::Inactive
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AsyncWait {
    File,
    Canceled,
    Timeout,
}

/// 等待 DMS 异步遮罩的结果：文件出现为成功；遮罩消失且无文件为取消；超时为失败。
fn wait_for_overlay_output(
    path: &Path,
    timeout_ms: u64,
    file_wait_ms: u64,
    runner: &dyn CommandRunner,
) -> AsyncWait {
    const POLL_MS: u64 = 120;
    const INITIAL_GRACE_MS: u64 = 800;
    const CANCEL_GRACE_MS: u64 = 400;
    let started = std::time::Instant::now();
    let mut seen_active = false;
    loop {
        if file_ready(path) {
            return AsyncWait::File;
        }
        let state = overlay_state(runner);
        if state == OverlayState::Active {
            seen_active = true;
            break;
        }
        if state == OverlayState::Unknown
            || started.elapsed().as_millis() as u64 >= INITIAL_GRACE_MS
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(POLL_MS));
    }
    if !seen_active {
        // 同步路径（无 DMS shell 回退或普通模式）：进程退出后文件应很快落盘。
        return if wait_for_output(path, file_wait_ms) {
            AsyncWait::File
        } else {
            AsyncWait::Canceled
        };
    }
    loop {
        if file_ready(path) {
            return AsyncWait::File;
        }
        if overlay_state(runner) == OverlayState::Inactive {
            return if wait_for_output(path, CANCEL_GRACE_MS) {
                AsyncWait::File
            } else {
                AsyncWait::Canceled
            };
        }
        if started.elapsed().as_millis() as u64 >= timeout_ms {
            return AsyncWait::Timeout;
        }
        std::thread::sleep(std::time::Duration::from_millis(POLL_MS));
    }
}

pub struct DmsCapture {
    timeout_ms: u64,
    file_wait_ms: u64,
    runner: Box<dyn CommandRunner>,
}

impl DmsCapture {
    pub fn new(timeout_ms: u64) -> Self {
        Self {
            timeout_ms,
            file_wait_ms: DEFAULT_FILE_WAIT_MS,
            runner: Box::new(RealRunner),
        }
    }

    pub fn with_runner(timeout_ms: u64, runner: Box<dyn CommandRunner>) -> Self {
        Self {
            timeout_ms,
            file_wait_ms: DEFAULT_FILE_WAIT_MS,
            runner,
        }
    }
}

pub fn compositor_supports_dms(hyprland_signature: Option<&str>, desktop: Option<&str>) -> bool {
    if hyprland_signature.is_some_and(|value| !value.trim().is_empty()) {
        return true;
    }
    let Some(desktop) = desktop else {
        return false;
    };
    let lower = desktop.to_ascii_lowercase();
    ["hyprland", "niri", "mango", "dms"]
        .iter()
        .any(|name| lower.contains(name))
}

pub fn build_dms_command(
    mode: CaptureMode,
    annotate: bool,
    dir: &Path,
    filename: &str,
) -> Result<(String, Vec<String>, bool)> {
    let (effective_mode, annotated) = match mode {
        CaptureMode::Draw => (CaptureMode::Draw, true),
        CaptureMode::Region if annotate => (CaptureMode::Draw, true),
        other => (other, false),
    };
    let out = dir.join(filename);
    let vars = vec![
        ("mode", effective_mode.as_str().to_string()),
        ("dir", dir.to_string_lossy().to_string()),
        ("name", filename.to_string()),
        ("out", out.to_string_lossy().to_string()),
    ];
    let mut args = expand_template(CAPTURE_TEMPLATE, &vars)?;
    if args.is_empty() {
        return Err(SnapreadError::Config("capture 命令模板为空".into()));
    }
    let program = args.remove(0);
    Ok((program, args, annotated))
}

impl CaptureBackend for DmsCapture {
    fn name(&self) -> &str {
        "dms"
    }

    fn probe(&self) -> Capabilities {
        let help_spec = CommandSpec::new("dms", vec!["screenshot".into(), "--help".into()], 5_000);
        let help_ok = self
            .runner
            .run(&help_spec)
            .map(|output| output.success())
            .unwrap_or(false);
        let compositor_ok = compositor_supports_dms(
            std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok().as_deref(),
            std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref(),
        );
        let available = help_ok && compositor_ok;
        Capabilities {
            available,
            region: true,
            window: true,
            full: true,
            scroll: true,
            host_annotate: true,
        }
    }

    fn capture(&self, req: &CaptureRequest) -> Result<CaptureOutput> {
        std::fs::create_dir_all(&req.dir).map_err(|err| {
            SnapreadError::io(format!("创建截图目录失败: {}", req.dir.display()), err)
        })?;
        let (program, args, annotated) =
            build_dms_command(req.mode, req.annotate, &req.dir, &req.filename)?;
        let spec = CommandSpec::new(program, args, self.timeout_ms);
        let output = self.runner.run(&spec)?;
        if output.timed_out {
            return Err(SnapreadError::Timeout(format!(
                "dms screenshot 超时（{} ms）",
                self.timeout_ms
            )));
        }
        let out_path = req.dir.join(&req.filename);
        // 成功与否以文件是否出现为准，而不是退出码：DMS shell 异步遮罩的 CLI 立即返回 0，
        // Esc 取消同样是 0；同步回退路径下进程退出后文件也可能稍晚落盘。
        match wait_for_overlay_output(
            &out_path,
            self.timeout_ms,
            self.file_wait_ms,
            self.runner.as_ref(),
        ) {
            AsyncWait::File => {}
            AsyncWait::Canceled => {
                return Err(SnapreadError::Canceled(format!(
                    "dms screenshot 未生成文件（退出码 {:?}）",
                    output.status_code
                )));
            }
            AsyncWait::Timeout => {
                return Err(SnapreadError::Timeout(format!(
                    "dms screenshot 超时（{} ms）",
                    self.timeout_ms
                )));
            }
        }
        if output.status_code != Some(0) {
            let detail = if !output.stderr.trim().is_empty() {
                &output.stderr
            } else {
                &output.stdout
            };
            return Err(SnapreadError::Backend(format!(
                "dms screenshot 失败（退出码 {:?}）: {}",
                output.status_code,
                truncate_text(detail, 300)
            )));
        }
        Ok(CaptureOutput {
            path: out_path,
            annotated,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::program_exists;
    use snapread_core::process::ProcessOutput;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    fn test_dir(tag: &str) -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(format!("{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    struct StubRunner {
        calls: Arc<Mutex<Vec<CommandSpec>>>,
        status: Option<i32>,
        timed_out: bool,
        create_file: Option<PathBuf>,
        stdout: String,
        stderr: String,
    }

    impl CommandRunner for StubRunner {
        fn run(&self, spec: &CommandSpec) -> Result<ProcessOutput> {
            self.calls.lock().unwrap().push(spec.clone());
            if let Some(path) = &self.create_file {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(path, b"png").unwrap();
            }
            Ok(ProcessOutput {
                status_code: self.status,
                stdout: self.stdout.clone(),
                stderr: self.stderr.clone(),
                timed_out: self.timed_out,
            })
        }
    }

    fn request(dir: PathBuf, mode: CaptureMode, annotate: bool) -> CaptureRequest {
        CaptureRequest {
            mode,
            dir,
            filename: "probe.png".into(),
            annotate,
        }
    }

    #[test]
    fn build_command_uses_template_and_draw_for_region_annotate() {
        let dir = Path::new("/tmp/shots");
        let (program, args, annotated) =
            build_dms_command(CaptureMode::Region, true, dir, "probe.png").unwrap();
        assert_eq!(program, "dms");
        assert_eq!(
            args,
            vec![
                "screenshot",
                "draw",
                "--dir",
                "/tmp/shots",
                "--filename",
                "probe.png",
                "--no-notify",
                "--no-clipboard"
            ]
        );
        assert!(annotated);

        let (_, args, annotated) =
            build_dms_command(CaptureMode::Region, false, dir, "probe.png").unwrap();
        assert_eq!(args[1], "region");
        assert!(!annotated);

        let (_, args, annotated) =
            build_dms_command(CaptureMode::Full, false, dir, "probe.png").unwrap();
        assert_eq!(args[1], "full");
        assert!(!annotated);

        let (_, args, annotated) =
            build_dms_command(CaptureMode::Draw, false, dir, "probe.png").unwrap();
        assert_eq!(args[1], "draw");
        assert!(annotated);
    }

    #[test]
    fn compositor_detection() {
        assert!(compositor_supports_dms(Some("sig"), Some("GNOME")));
        assert!(compositor_supports_dms(None, Some("Hyprland")));
        assert!(compositor_supports_dms(None, Some("niri")));
        assert!(compositor_supports_dms(None, Some("Mango")));
        assert!(!compositor_supports_dms(None, Some("GNOME")));
        assert!(!compositor_supports_dms(None, None));
    }

    #[test]
    fn wait_for_output_waits_for_late_file_and_times_out() {
        let dir = test_dir("dms-wait");
        let late = dir.join("late.png");
        let writer = late.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            std::fs::write(writer, b"png").unwrap();
        });
        assert!(wait_for_output(&late, 1_000));
        let missing = dir.join("missing.png");
        assert!(!wait_for_output(&missing, 30));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn capture_success_returns_exact_path() {
        let dir = test_dir("dms-ok");
        let calls = Arc::new(Mutex::new(Vec::new()));
        let out = dir.join("probe.png");
        let runner = StubRunner {
            calls: calls.clone(),
            status: Some(0),
            timed_out: false,
            create_file: Some(out.clone()),
            stdout: "{\"status\":\"success\"}".into(),
            stderr: String::new(),
        };
        let backend = DmsCapture::with_runner(1000, Box::new(runner));
        let result = backend
            .capture(&request(dir.clone(), CaptureMode::Full, false))
            .unwrap();
        assert_eq!(result.path, out);
        assert!(!result.annotated);
        assert_eq!(calls.lock().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn capture_no_file_maps_to_canceled() {
        let dir = test_dir("dms-cancel");
        let runner = StubRunner {
            calls: Arc::new(Mutex::new(Vec::new())),
            status: Some(1),
            timed_out: false,
            create_file: None,
            stdout: String::new(),
            stderr: String::new(),
        };
        let backend = DmsCapture::with_runner(1000, Box::new(runner));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Region, false))
            .unwrap_err();
        assert_eq!(err.exit_code(), snapread_core::ExitCode::Canceled);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn capture_nonzero_with_file_maps_to_failure() {
        let dir = test_dir("dms-fail");
        let out = dir.join("probe.png");
        let runner = StubRunner {
            calls: Arc::new(Mutex::new(Vec::new())),
            status: Some(3),
            timed_out: false,
            create_file: Some(out),
            stdout: String::new(),
            stderr: "boom".into(),
        };
        let backend = DmsCapture::with_runner(1000, Box::new(runner));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Full, false))
            .unwrap_err();
        assert_eq!(err.exit_code(), snapread_core::ExitCode::Failure);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn capture_timeout_maps_to_failure() {
        let dir = test_dir("dms-timeout");
        let runner = StubRunner {
            calls: Arc::new(Mutex::new(Vec::new())),
            status: None,
            timed_out: true,
            create_file: None,
            stdout: String::new(),
            stderr: String::new(),
        };
        let backend = DmsCapture::with_runner(50, Box::new(runner));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Full, false))
            .unwrap_err();
        assert!(matches!(err, SnapreadError::Timeout(_)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn annotated_region_marks_output_annotated() {
        let dir = test_dir("dms-annotated");
        let out = dir.join("probe.png");
        let runner = StubRunner {
            calls: Arc::new(Mutex::new(Vec::new())),
            status: Some(0),
            timed_out: false,
            create_file: Some(out.clone()),
            stdout: String::new(),
            stderr: String::new(),
        };
        let backend = DmsCapture::with_runner(1000, Box::new(runner));
        let result = backend
            .capture(&request(dir.clone(), CaptureMode::Region, true))
            .unwrap();
        assert!(result.annotated);
        let _ = std::fs::remove_dir_all(dir);
    }

    struct AsyncStubRunner {
        calls: Arc<Mutex<Vec<CommandSpec>>>,
        surfaces_calls: Arc<AtomicUsize>,
        active_calls: usize,
    }

    impl CommandRunner for AsyncStubRunner {
        fn run(&self, spec: &CommandSpec) -> Result<ProcessOutput> {
            self.calls.lock().unwrap().push(spec.clone());
            if spec.program == "hyprctl" {
                let n = self.surfaces_calls.fetch_add(1, Ordering::SeqCst);
                let stdout = if n < self.active_calls {
                    r#"{"HDMI-A-1":{"levels":{"2":[{"namespace":"dms:screenshot-markup"}]}}}"#
                } else {
                    r#"{"HDMI-A-1":{"levels":{"0":[{"namespace":"dms:bar"}]}}}"#
                };
                return Ok(ProcessOutput {
                    status_code: Some(0),
                    stdout: stdout.into(),
                    stderr: String::new(),
                    timed_out: false,
                });
            }
            // dms screenshot draw: DMS shell 接管，CLI 立即返回 0，文件稍后由守护进程写入。
            Ok(ProcessOutput {
                status_code: Some(0),
                stdout: String::new(),
                stderr: String::new(),
                timed_out: false,
            })
        }
    }

    #[test]
    fn async_overlay_waits_for_file_from_dms_shell() {
        let dir = test_dir("dms-async-ok");
        let out = dir.join("probe.png");
        let writer = out.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            std::fs::write(writer, b"png").unwrap();
        });
        let runner = AsyncStubRunner {
            calls: Arc::new(Mutex::new(Vec::new())),
            surfaces_calls: Arc::new(AtomicUsize::new(0)),
            active_calls: 100,
        };
        let backend = DmsCapture::with_runner(5_000, Box::new(runner));
        let result = backend
            .capture(&request(dir.clone(), CaptureMode::Region, true))
            .unwrap();
        assert_eq!(result.path, out);
        assert!(result.annotated);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn async_overlay_dismiss_without_file_maps_to_canceled() {
        let dir = test_dir("dms-async-cancel");
        let runner = AsyncStubRunner {
            calls: Arc::new(Mutex::new(Vec::new())),
            surfaces_calls: Arc::new(AtomicUsize::new(0)),
            active_calls: 2,
        };
        let backend = DmsCapture::with_runner(5_000, Box::new(runner));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Region, true))
            .unwrap_err();
        assert_eq!(err.exit_code(), snapread_core::ExitCode::Canceled);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn dms_binary_probe_uses_real_dms_if_present() {
        if program_exists("dms").is_none() {
            return;
        }
        let backend = DmsCapture::new(1000);
        let caps = backend.probe();
        assert!(caps.region && caps.window && caps.full && caps.scroll && caps.host_annotate);
    }
}
