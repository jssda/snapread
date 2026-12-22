use crate::runner::{program_exists, truncate_text, CommandRunner, RealRunner};
use snapread_core::model::{Capabilities, CaptureMode, CaptureOutput, CaptureRequest};
use snapread_core::process::CommandSpec;
use snapread_core::traits::CaptureBackend;
use snapread_core::{Result, SnapreadError};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum X11Tool {
    Maim,
    Scrot,
}

impl X11Tool {
    pub fn program(self) -> &'static str {
        match self {
            Self::Maim => "maim",
            Self::Scrot => "scrot",
        }
    }
}

pub fn detect_x11_tool(has_maim: bool, has_scrot: bool) -> Option<X11Tool> {
    if has_maim {
        Some(X11Tool::Maim)
    } else if has_scrot {
        Some(X11Tool::Scrot)
    } else {
        None
    }
}

pub fn x11_session_available(display: &str, wayland_display: &str, session_type: &str) -> bool {
    let has_display = !display.trim().is_empty();
    let has_wayland =
        !wayland_display.trim().is_empty() || session_type.eq_ignore_ascii_case("wayland");
    has_display && !has_wayland
}

pub fn build_x11_command(
    tool: X11Tool,
    mode: CaptureMode,
    out: &Path,
) -> Result<(String, Vec<String>)> {
    let out_arg = out.to_string_lossy().to_string();
    match mode {
        CaptureMode::Region => Ok((tool.program().into(), vec!["-s".into(), out_arg])),
        CaptureMode::Full => Ok((tool.program().into(), vec![out_arg])),
        other => Err(SnapreadError::Unavailable(format!(
            "capture-x11 不支持抓图模式 {}",
            other.as_str()
        ))),
    }
}

pub fn capabilities_for(tool: Option<X11Tool>, session_ok: bool) -> Capabilities {
    Capabilities {
        available: tool.is_some() && session_ok,
        region: true,
        window: false,
        full: true,
        scroll: false,
        host_annotate: false,
    }
}

pub struct X11Capture {
    timeout_ms: u64,
    runner: Box<dyn CommandRunner>,
    tool: Option<X11Tool>,
}

impl X11Capture {
    pub fn new(timeout_ms: u64) -> Self {
        Self {
            timeout_ms,
            runner: Box::new(RealRunner),
            tool: None,
        }
    }

    pub fn with_runner(timeout_ms: u64, tool: X11Tool, runner: Box<dyn CommandRunner>) -> Self {
        Self {
            timeout_ms,
            runner,
            tool: Some(tool),
        }
    }

    fn resolved_tool(&self) -> Option<X11Tool> {
        self.tool.or_else(|| {
            detect_x11_tool(
                program_exists("maim").is_some(),
                program_exists("scrot").is_some(),
            )
        })
    }
}

impl CaptureBackend for X11Capture {
    fn name(&self) -> &str {
        "x11"
    }

    fn probe(&self) -> Capabilities {
        let display = std::env::var("DISPLAY").unwrap_or_default();
        let wayland_display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
        let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
        let session_ok = x11_session_available(&display, &wayland_display, &session_type);
        capabilities_for(self.resolved_tool(), session_ok)
    }

    fn capture(&self, req: &CaptureRequest) -> Result<CaptureOutput> {
        if req.annotate {
            return Err(SnapreadError::Unavailable(
                "capture-x11 不支持宿主标注".into(),
            ));
        }
        let tool = self
            .resolved_tool()
            .ok_or_else(|| SnapreadError::Unavailable("capture-x11 需要 maim 或 scrot".into()))?;
        std::fs::create_dir_all(&req.dir).map_err(|err| {
            SnapreadError::io(format!("创建截图目录失败: {}", req.dir.display()), err)
        })?;
        let out_path = req.dir.join(&req.filename);
        let (program, args) = build_x11_command(tool, req.mode, &out_path)?;
        let spec = CommandSpec::new(program, args, self.timeout_ms);
        let output = self.runner.run(&spec)?;
        if output.timed_out {
            return Err(SnapreadError::Timeout(format!(
                "{} 超时（{} ms）",
                tool.program(),
                self.timeout_ms
            )));
        }
        if !out_path.exists() {
            return Err(SnapreadError::Canceled(format!(
                "{} 未生成文件（退出码 {:?}）",
                tool.program(),
                output.status_code
            )));
        }
        if output.status_code != Some(0) {
            let detail = if !output.stderr.trim().is_empty() {
                &output.stderr
            } else {
                &output.stdout
            };
            return Err(SnapreadError::Backend(format!(
                "{} 失败（退出码 {:?}）: {}",
                tool.program(),
                output.status_code,
                truncate_text(detail, 300)
            )));
        }
        Ok(CaptureOutput {
            path: out_path,
            annotated: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use snapread_core::process::ProcessOutput;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    type Responder = Box<dyn Fn(&CommandSpec) -> Result<ProcessOutput> + Send + Sync>;

    struct ScriptedRunner {
        calls: Arc<Mutex<Vec<CommandSpec>>>,
        responder: Responder,
    }

    impl ScriptedRunner {
        fn new(
            calls: Arc<Mutex<Vec<CommandSpec>>>,
            responder: impl Fn(&CommandSpec) -> Result<ProcessOutput> + Send + Sync + 'static,
        ) -> Self {
            Self {
                calls,
                responder: Box::new(responder),
            }
        }
    }

    impl CommandRunner for ScriptedRunner {
        fn run(&self, spec: &CommandSpec) -> Result<ProcessOutput> {
            self.calls.lock().unwrap().push(spec.clone());
            (self.responder)(spec)
        }
    }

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

    fn request(dir: PathBuf, mode: CaptureMode, annotate: bool) -> CaptureRequest {
        CaptureRequest {
            mode,
            dir,
            filename: "probe.png".into(),
            annotate,
        }
    }

    fn output(status_code: Option<i32>, timed_out: bool, stderr: &str) -> ProcessOutput {
        ProcessOutput {
            status_code,
            stdout: String::new(),
            stderr: stderr.into(),
            timed_out,
        }
    }

    #[test]
    fn tool_detection_prefers_maim() {
        assert_eq!(detect_x11_tool(true, true), Some(X11Tool::Maim));
        assert_eq!(detect_x11_tool(true, false), Some(X11Tool::Maim));
        assert_eq!(detect_x11_tool(false, true), Some(X11Tool::Scrot));
        assert_eq!(detect_x11_tool(false, false), None);
    }

    #[test]
    fn session_detection_requires_x11_without_wayland() {
        assert!(x11_session_available(":0", "", ""));
        assert!(x11_session_available(":0", "", "x11"));
        assert!(!x11_session_available("", "", ""));
        assert!(!x11_session_available(":0", "wayland-1", ""));
        assert!(!x11_session_available(":0", "", "wayland"));
        assert!(!x11_session_available(":0", "", "WAYLAND"));
    }

    #[test]
    fn command_construction_for_maim_and_scrot() {
        let out = Path::new("/tmp/out.png");
        let (program, args) = build_x11_command(X11Tool::Maim, CaptureMode::Region, out).unwrap();
        assert_eq!(program, "maim");
        assert_eq!(args, vec!["-s", "/tmp/out.png"]);

        let (program, args) = build_x11_command(X11Tool::Maim, CaptureMode::Full, out).unwrap();
        assert_eq!(program, "maim");
        assert_eq!(args, vec!["/tmp/out.png"]);

        let (program, args) = build_x11_command(X11Tool::Scrot, CaptureMode::Region, out).unwrap();
        assert_eq!(program, "scrot");
        assert_eq!(args, vec!["-s", "/tmp/out.png"]);

        let (program, args) = build_x11_command(X11Tool::Scrot, CaptureMode::Full, out).unwrap();
        assert_eq!(program, "scrot");
        assert_eq!(args, vec!["/tmp/out.png"]);

        assert!(build_x11_command(X11Tool::Maim, CaptureMode::Window, out).is_err());
    }

    #[test]
    fn probe_capabilities() {
        let caps = capabilities_for(Some(X11Tool::Maim), true);
        assert!(caps.available && caps.region && caps.full);
        assert!(!caps.window && !caps.scroll && !caps.host_annotate);
        assert!(!capabilities_for(Some(X11Tool::Maim), false).available);
        assert!(!capabilities_for(None, true).available);
    }

    #[test]
    fn region_capture_creates_output() {
        let dir = test_dir("x11-region");
        let out = dir.join("probe.png");
        let calls = Arc::new(Mutex::new(Vec::new()));
        let out_clone = out.clone();
        let runner = ScriptedRunner::new(calls.clone(), move |_spec| {
            std::fs::write(&out_clone, b"png").unwrap();
            Ok(output(Some(0), false, ""))
        });
        let backend = X11Capture::with_runner(1000, X11Tool::Scrot, Box::new(runner));
        let result = backend
            .capture(&request(dir.clone(), CaptureMode::Region, false))
            .unwrap();
        assert_eq!(result.path, out);
        assert!(!result.annotated);
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].program, "scrot");
        assert_eq!(calls[0].args, vec!["-s", out.to_string_lossy().as_ref()]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn no_file_maps_to_canceled() {
        let dir = test_dir("x11-cancel");
        let calls = Arc::new(Mutex::new(Vec::new()));
        let runner = ScriptedRunner::new(calls, |_spec| Ok(output(Some(1), false, "")));
        let backend = X11Capture::with_runner(1000, X11Tool::Maim, Box::new(runner));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Region, false))
            .unwrap_err();
        assert_eq!(err.exit_code(), snapread_core::ExitCode::Canceled);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn nonzero_with_file_maps_to_failure() {
        let dir = test_dir("x11-fail");
        let out = dir.join("probe.png");
        let out_clone = out.clone();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let runner = ScriptedRunner::new(calls, move |_spec| {
            std::fs::write(&out_clone, b"png").unwrap();
            Ok(output(Some(2), false, "boom"))
        });
        let backend = X11Capture::with_runner(1000, X11Tool::Maim, Box::new(runner));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Full, false))
            .unwrap_err();
        assert_eq!(err.exit_code(), snapread_core::ExitCode::Failure);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn timeout_and_unsupported_modes_are_errors() {
        let dir = test_dir("x11-errors");
        let calls = Arc::new(Mutex::new(Vec::new()));
        let runner = ScriptedRunner::new(calls, |_spec| Ok(output(None, true, "")));
        let backend = X11Capture::with_runner(50, X11Tool::Maim, Box::new(runner));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Full, false))
            .unwrap_err();
        assert!(matches!(err, SnapreadError::Timeout(_)));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Window, false))
            .unwrap_err();
        assert!(matches!(err, SnapreadError::Unavailable(_)));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Full, true))
            .unwrap_err();
        assert!(matches!(err, SnapreadError::Unavailable(_)));
        let _ = std::fs::remove_dir_all(dir);
    }
}
