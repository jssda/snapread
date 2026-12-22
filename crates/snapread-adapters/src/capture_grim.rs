use crate::runner::{program_exists, truncate_text, CommandRunner, RealRunner};
use snapread_core::model::{Capabilities, CaptureMode, CaptureOutput, CaptureRequest};
use snapread_core::process::{CommandSpec, ProcessOutput};
use snapread_core::traits::CaptureBackend;
use snapread_core::{Result, SnapreadError};
use std::path::Path;

pub fn build_slurp_command(timeout_ms: u64) -> CommandSpec {
    CommandSpec::new("slurp", vec!["-o".into()], timeout_ms)
}

pub fn build_hyprctl_activewindow_command(timeout_ms: u64) -> CommandSpec {
    CommandSpec::new(
        "hyprctl",
        vec!["activewindow".into(), "-j".into()],
        timeout_ms,
    )
}

pub fn build_grim_geometry_command(geometry: &str, out: &Path) -> (String, Vec<String>) {
    (
        "grim".into(),
        vec![
            "-g".into(),
            geometry.into(),
            out.to_string_lossy().to_string(),
        ],
    )
}

pub fn build_grim_full_command(out: &Path) -> (String, Vec<String>) {
    ("grim".into(), vec![out.to_string_lossy().to_string()])
}

fn parse_pair(input: &str, sep: char) -> Option<(i64, i64)> {
    let (left, right) = input.split_once(sep)?;
    Some((left.trim().parse().ok()?, right.trim().parse().ok()?))
}

pub fn parse_slurp_geometry(stdout: &str) -> Result<String> {
    let line = stdout.trim().lines().next().unwrap_or("").trim();
    if line.is_empty() {
        return Err(SnapreadError::Canceled("slurp 未返回选区".into()));
    }
    let mut parts = line.split_whitespace();
    let coords = parts
        .next()
        .ok_or_else(|| SnapreadError::Parse(format!("无法解析 slurp 几何: {line}")))?;
    let size = parts
        .next()
        .ok_or_else(|| SnapreadError::Parse(format!("无法解析 slurp 几何: {line}")))?;
    if parts.next().is_some() {
        return Err(SnapreadError::Parse(format!("无法解析 slurp 几何: {line}")));
    }
    let (x, y) = parse_pair(coords, ',')
        .ok_or_else(|| SnapreadError::Parse(format!("无法解析 slurp 坐标: {line}")))?;
    let (w, h) = parse_pair(size, 'x')
        .ok_or_else(|| SnapreadError::Parse(format!("无法解析 slurp 尺寸: {line}")))?;
    if w <= 0 || h <= 0 {
        return Err(SnapreadError::Parse(format!("slurp 尺寸非法: {line}")));
    }
    Ok(format!("{x},{y} {w}x{h}"))
}

fn json_i64(value: &serde_json::Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|number| number.round() as i64))
}

pub fn parse_hyprctl_geometry(stdout: &str) -> Result<String> {
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).map_err(|err| {
        SnapreadError::Parse(format!("解析 hyprctl activewindow JSON 失败: {err}"))
    })?;
    let at = value
        .get("at")
        .and_then(|item| item.as_array())
        .ok_or_else(|| SnapreadError::Parse("hyprctl activewindow 缺少 at".into()))?;
    let size = value
        .get("size")
        .and_then(|item| item.as_array())
        .ok_or_else(|| SnapreadError::Parse("hyprctl activewindow 缺少 size".into()))?;
    if at.len() < 2 || size.len() < 2 {
        return Err(SnapreadError::Parse(
            "hyprctl activewindow 的 at/size 长度不足".into(),
        ));
    }
    let x = json_i64(&at[0])
        .ok_or_else(|| SnapreadError::Parse("hyprctl activewindow 的 at[0] 非数字".into()))?;
    let y = json_i64(&at[1])
        .ok_or_else(|| SnapreadError::Parse("hyprctl activewindow 的 at[1] 非数字".into()))?;
    let w = json_i64(&size[0])
        .ok_or_else(|| SnapreadError::Parse("hyprctl activewindow 的 size[0] 非数字".into()))?;
    let h = json_i64(&size[1])
        .ok_or_else(|| SnapreadError::Parse("hyprctl activewindow 的 size[1] 非数字".into()))?;
    if w <= 0 || h <= 0 {
        return Err(SnapreadError::Parse(
            "hyprctl activewindow 的窗口尺寸非法".into(),
        ));
    }
    Ok(format!("{x},{y} {w}x{h}"))
}

pub fn capabilities_for(has_grim: bool, has_slurp: bool) -> Capabilities {
    Capabilities {
        available: has_grim && has_slurp,
        region: true,
        window: true,
        full: true,
        scroll: false,
        host_annotate: false,
    }
}

pub struct GrimCapture {
    timeout_ms: u64,
    runner: Box<dyn CommandRunner>,
}

impl GrimCapture {
    pub fn new(timeout_ms: u64) -> Self {
        Self {
            timeout_ms,
            runner: Box::new(RealRunner),
        }
    }

    pub fn with_runner(timeout_ms: u64, runner: Box<dyn CommandRunner>) -> Self {
        Self { timeout_ms, runner }
    }

    fn finish(&self, output: &ProcessOutput, out_path: &Path) -> Result<CaptureOutput> {
        if output.timed_out {
            return Err(SnapreadError::Timeout(format!(
                "grim 超时（{} ms）",
                self.timeout_ms
            )));
        }
        if !out_path.exists() {
            return Err(SnapreadError::Canceled(format!(
                "grim 未生成文件（退出码 {:?}）",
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
                "grim 失败（退出码 {:?}）: {}",
                output.status_code,
                truncate_text(detail, 300)
            )));
        }
        Ok(CaptureOutput {
            path: out_path.to_path_buf(),
            annotated: false,
        })
    }

    fn run_grim_command(
        &self,
        program: String,
        args: Vec<String>,
        out_path: &Path,
    ) -> Result<CaptureOutput> {
        let spec = CommandSpec::new(program, args, self.timeout_ms);
        let output = self.runner.run(&spec)?;
        self.finish(&output, out_path)
    }

    fn run_slurp(&self) -> Result<String> {
        let output = self.runner.run(&build_slurp_command(self.timeout_ms))?;
        if output.timed_out {
            return Err(SnapreadError::Timeout(format!(
                "slurp 超时（{} ms）",
                self.timeout_ms
            )));
        }
        if !output.success() || output.stdout.trim().is_empty() {
            return Err(SnapreadError::Canceled(format!(
                "slurp 未返回选区（退出码 {:?}）",
                output.status_code
            )));
        }
        parse_slurp_geometry(&output.stdout)
    }

    fn run_hyprctl_geometry(&self) -> Result<String> {
        let output = self
            .runner
            .run(&build_hyprctl_activewindow_command(self.timeout_ms))?;
        if output.timed_out {
            return Err(SnapreadError::Timeout(format!(
                "hyprctl 超时（{} ms）",
                self.timeout_ms
            )));
        }
        if !output.success() {
            let detail = if !output.stderr.trim().is_empty() {
                &output.stderr
            } else {
                &output.stdout
            };
            return Err(SnapreadError::Backend(format!(
                "hyprctl activewindow 失败（退出码 {:?}）: {}",
                output.status_code,
                truncate_text(detail, 300)
            )));
        }
        let trimmed = output.stdout.trim();
        if trimmed.is_empty() || trimmed == "{}" {
            return Err(SnapreadError::Canceled("没有活动窗口".into()));
        }
        parse_hyprctl_geometry(&output.stdout)
    }
}

impl CaptureBackend for GrimCapture {
    fn name(&self) -> &str {
        "grim"
    }

    fn probe(&self) -> Capabilities {
        capabilities_for(
            program_exists("grim").is_some(),
            program_exists("slurp").is_some(),
        )
    }

    fn capture(&self, req: &CaptureRequest) -> Result<CaptureOutput> {
        if req.annotate {
            return Err(SnapreadError::Unavailable(
                "capture-grim 不支持宿主标注".into(),
            ));
        }
        std::fs::create_dir_all(&req.dir).map_err(|err| {
            SnapreadError::io(format!("创建截图目录失败: {}", req.dir.display()), err)
        })?;
        let out_path = req.dir.join(&req.filename);
        match req.mode {
            CaptureMode::Region => {
                let geometry = self.run_slurp()?;
                let (program, args) = build_grim_geometry_command(&geometry, &out_path);
                self.run_grim_command(program, args, &out_path)
            }
            CaptureMode::Window => {
                let geometry = self.run_hyprctl_geometry()?;
                let (program, args) = build_grim_geometry_command(&geometry, &out_path);
                self.run_grim_command(program, args, &out_path)
            }
            CaptureMode::Full => {
                let (program, args) = build_grim_full_command(&out_path);
                self.run_grim_command(program, args, &out_path)
            }
            other => Err(SnapreadError::Unavailable(format!(
                "capture-grim 不支持抓图模式 {}",
                other.as_str()
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn output(status_code: Option<i32>, stdout: &str, stderr: &str) -> ProcessOutput {
        ProcessOutput {
            status_code,
            stdout: stdout.into(),
            stderr: stderr.into(),
            timed_out: false,
        }
    }

    #[test]
    fn slurp_geometry_parsing() {
        assert_eq!(
            parse_slurp_geometry("10,20 300x200\n").unwrap(),
            "10,20 300x200"
        );
        assert_eq!(
            parse_slurp_geometry("-100,-50 640x480").unwrap(),
            "-100,-50 640x480"
        );
        assert!(matches!(
            parse_slurp_geometry(""),
            Err(SnapreadError::Canceled(_))
        ));
        assert!(parse_slurp_geometry("bogus").is_err());
        assert!(parse_slurp_geometry("10,20 0x200").is_err());
        assert!(parse_slurp_geometry("10,20 300x200 extra").is_err());
    }

    #[test]
    fn hyprctl_geometry_parsing() {
        let json = r#"{"at":[100,200],"size":[800,600],"class":"kitty"}"#;
        assert_eq!(parse_hyprctl_geometry(json).unwrap(), "100,200 800x600");
        let float_json = r#"{"at":[-10.0,20.4],"size":[640.0,480.0]}"#;
        assert_eq!(
            parse_hyprctl_geometry(float_json).unwrap(),
            "-10,20 640x480"
        );
        assert!(parse_hyprctl_geometry("{}").is_err());
        assert!(parse_hyprctl_geometry("not json").is_err());
        assert!(parse_hyprctl_geometry(r#"{"at":[1,2],"size":[0,10]}"#).is_err());
    }

    #[test]
    fn command_construction() {
        let slurp = build_slurp_command(1234);
        assert_eq!(slurp.program, "slurp");
        assert_eq!(slurp.args, vec!["-o"]);
        assert_eq!(slurp.timeout_ms, 1234);

        let hyprctl = build_hyprctl_activewindow_command(1234);
        assert_eq!(hyprctl.program, "hyprctl");
        assert_eq!(hyprctl.args, vec!["activewindow", "-j"]);

        let out = Path::new("/tmp/out.png");
        let (program, args) = build_grim_geometry_command("10,20 300x200", out);
        assert_eq!(program, "grim");
        assert_eq!(args, vec!["-g", "10,20 300x200", "/tmp/out.png"]);

        let (program, args) = build_grim_full_command(out);
        assert_eq!(program, "grim");
        assert_eq!(args, vec!["/tmp/out.png"]);
    }

    #[test]
    fn probe_capabilities() {
        let caps = capabilities_for(true, true);
        assert!(caps.available && caps.region && caps.window && caps.full);
        assert!(!caps.scroll && !caps.host_annotate);
        assert!(!capabilities_for(true, false).available);
        assert!(!capabilities_for(false, true).available);
        assert!(!capabilities_for(false, false).available);
    }

    #[test]
    fn region_capture_runs_slurp_then_grim() {
        let dir = test_dir("grim-region");
        let out = dir.join("probe.png");
        let calls = Arc::new(Mutex::new(Vec::new()));
        let out_clone = out.clone();
        let runner = ScriptedRunner::new(calls.clone(), move |spec| {
            if spec.program == "slurp" {
                Ok(output(Some(0), "10,20 300x200\n", ""))
            } else {
                std::fs::write(&out_clone, b"png").unwrap();
                Ok(output(Some(0), "", ""))
            }
        });
        let backend = GrimCapture::with_runner(1000, Box::new(runner));
        let result = backend
            .capture(&request(dir.clone(), CaptureMode::Region, false))
            .unwrap();
        assert_eq!(result.path, out);
        assert!(!result.annotated);
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].program, "slurp");
        assert_eq!(calls[0].args, vec!["-o"]);
        assert_eq!(calls[1].program, "grim");
        assert_eq!(
            calls[1].args,
            vec!["-g", "10,20 300x200", out.to_string_lossy().as_ref()]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn window_capture_uses_hyprctl_geometry() {
        let dir = test_dir("grim-window");
        let out = dir.join("probe.png");
        let calls = Arc::new(Mutex::new(Vec::new()));
        let out_clone = out.clone();
        let runner = ScriptedRunner::new(calls.clone(), move |spec| {
            if spec.program == "hyprctl" {
                Ok(output(Some(0), r#"{"at":[100,200],"size":[800,600]}"#, ""))
            } else {
                std::fs::write(&out_clone, b"png").unwrap();
                Ok(output(Some(0), "", ""))
            }
        });
        let backend = GrimCapture::with_runner(1000, Box::new(runner));
        let result = backend
            .capture(&request(dir.clone(), CaptureMode::Window, false))
            .unwrap();
        assert_eq!(result.path, out);
        let calls = calls.lock().unwrap();
        assert_eq!(calls[0].program, "hyprctl");
        assert_eq!(calls[0].args, vec!["activewindow", "-j"]);
        assert_eq!(
            calls[1].args,
            vec!["-g", "100,200 800x600", out.to_string_lossy().as_ref()]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn full_capture_runs_grim_without_geometry() {
        let dir = test_dir("grim-full");
        let out = dir.join("probe.png");
        let calls = Arc::new(Mutex::new(Vec::new()));
        let out_clone = out.clone();
        let runner = ScriptedRunner::new(calls.clone(), move |_spec| {
            std::fs::write(&out_clone, b"png").unwrap();
            Ok(output(Some(0), "", ""))
        });
        let backend = GrimCapture::with_runner(1000, Box::new(runner));
        backend
            .capture(&request(dir.clone(), CaptureMode::Full, false))
            .unwrap();
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].program, "grim");
        assert_eq!(calls[0].args, vec![out.to_string_lossy().to_string()]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn slurp_cancel_maps_to_canceled() {
        let dir = test_dir("grim-slurp-cancel");
        let calls = Arc::new(Mutex::new(Vec::new()));
        let runner = ScriptedRunner::new(calls.clone(), |_spec| Ok(output(Some(1), "", "")));
        let backend = GrimCapture::with_runner(1000, Box::new(runner));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Region, false))
            .unwrap_err();
        assert_eq!(err.exit_code(), snapread_core::ExitCode::Canceled);
        assert_eq!(calls.lock().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn grim_no_file_maps_to_canceled() {
        let dir = test_dir("grim-nofile");
        let calls = Arc::new(Mutex::new(Vec::new()));
        let runner = ScriptedRunner::new(calls, |_spec| Ok(output(Some(0), "", "")));
        let backend = GrimCapture::with_runner(1000, Box::new(runner));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Full, false))
            .unwrap_err();
        assert_eq!(err.exit_code(), snapread_core::ExitCode::Canceled);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn grim_nonzero_with_file_maps_to_failure() {
        let dir = test_dir("grim-fail");
        let out = dir.join("probe.png");
        let out_clone = out.clone();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let runner = ScriptedRunner::new(calls, move |_spec| {
            std::fs::write(&out_clone, b"png").unwrap();
            Ok(output(Some(2), "", "boom"))
        });
        let backend = GrimCapture::with_runner(1000, Box::new(runner));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Full, false))
            .unwrap_err();
        assert_eq!(err.exit_code(), snapread_core::ExitCode::Failure);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn timeouts_map_to_failure() {
        let dir = test_dir("grim-timeout");
        let calls = Arc::new(Mutex::new(Vec::new()));
        let runner = ScriptedRunner::new(calls, |_spec| {
            Ok(ProcessOutput {
                status_code: None,
                stdout: String::new(),
                stderr: String::new(),
                timed_out: true,
            })
        });
        let backend = GrimCapture::with_runner(50, Box::new(runner));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Region, false))
            .unwrap_err();
        assert!(matches!(err, SnapreadError::Timeout(_)));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Full, false))
            .unwrap_err();
        assert!(matches!(err, SnapreadError::Timeout(_)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unsupported_mode_and_host_annotate_are_rejected() {
        let dir = test_dir("grim-unsupported");
        let calls = Arc::new(Mutex::new(Vec::new()));
        let runner = ScriptedRunner::new(calls, |_spec| Ok(output(Some(0), "", "")));
        let backend = GrimCapture::with_runner(1000, Box::new(runner));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Scroll, false))
            .unwrap_err();
        assert!(matches!(err, SnapreadError::Unavailable(_)));
        let err = backend
            .capture(&request(dir.clone(), CaptureMode::Region, true))
            .unwrap_err();
        assert!(matches!(err, SnapreadError::Unavailable(_)));
        let _ = std::fs::remove_dir_all(dir);
    }
}
