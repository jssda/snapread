//! xdg-desktop-portal Screenshot 适配器.
//!
//! 选用 gdbus 子进程而不是 zbus: 仓库不需要引入异步运行时和大量 D-Bus 依赖,
//! 也符合 snapread "外部交互只用命令行 + 文件/JSON" 的约束.
//! 流程: 先启动 gdbus monitor 监听响应信号, 再调用
//! org.freedesktop.portal.Screenshot.Screenshot(interactive=true) 获取请求句柄,
//! 等待 org.freedesktop.portal.Request.Response, 最后把返回的 file:// uri 拷贝到 {out}.

use crate::runner::{truncate_text, CommandRunner, RealRunner};
use snapread_core::model::{Capabilities, CaptureMode, CaptureOutput, CaptureRequest};
use snapread_core::process::{run_command, CommandSpec};
use snapread_core::traits::CaptureBackend;
use snapread_core::{Result, SnapreadError};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const PORTAL_DEST: &str = "org.freedesktop.portal.Desktop";
pub const PORTAL_OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";
pub const PORTAL_SCREENSHOT_METHOD: &str = "org.freedesktop.portal.Screenshot.Screenshot";
pub const PORTAL_RESPONSE_SIGNAL: &str = "org.freedesktop.portal.Request.Response";
pub const PORTAL_SCREENSHOT_INTERFACE: &str = "org.freedesktop.portal.Screenshot";

pub fn gdbus_call_args(token: &str) -> Vec<String> {
    vec![
        "call".into(),
        "--session".into(),
        "--dest".into(),
        PORTAL_DEST.into(),
        "--object-path".into(),
        PORTAL_OBJECT_PATH.into(),
        "--method".into(),
        PORTAL_SCREENSHOT_METHOD.into(),
        "''".into(),
        format!("{{'handle_token': <'{token}'>, 'interactive': <true>}}"),
    ]
}

pub fn gdbus_monitor_args() -> Vec<String> {
    vec![
        "monitor".into(),
        "--session".into(),
        "--dest".into(),
        PORTAL_DEST.into(),
    ]
}

pub fn gdbus_introspect_args() -> Vec<String> {
    vec![
        "introspect".into(),
        "--session".into(),
        "--dest".into(),
        PORTAL_DEST.into(),
        "--object-path".into(),
        PORTAL_OBJECT_PATH.into(),
    ]
}

pub fn build_gdbus_call_spec(token: &str, timeout_ms: u64) -> CommandSpec {
    CommandSpec::new("gdbus", gdbus_call_args(token), timeout_ms)
}

pub fn build_gdbus_monitor_spec(timeout_ms: u64) -> CommandSpec {
    CommandSpec::new("gdbus", gdbus_monitor_args(), timeout_ms)
}

pub fn build_gdbus_introspect_spec(timeout_ms: u64) -> CommandSpec {
    CommandSpec::new("gdbus", gdbus_introspect_args(), timeout_ms)
}

pub fn parse_gdbus_handle_path(stdout: &str) -> Result<String> {
    let trimmed = stdout.trim();
    let marker = "objectpath '";
    let start = trimmed
        .find(marker)
        .map(|idx| idx + marker.len())
        .ok_or_else(|| {
            SnapreadError::Parse(format!(
                "无法解析 portal 请求句柄: {}",
                truncate_text(trimmed, 200)
            ))
        })?;
    let rest = &trimmed[start..];
    let end = rest
        .find('\'')
        .ok_or_else(|| SnapreadError::Parse("portal 请求句柄缺少结束引号".into()))?;
    let path = &rest[..end];
    if !path.starts_with('/') {
        return Err(SnapreadError::Parse(format!(
            "portal 请求句柄不是对象路径: {path}"
        )));
    }
    Ok(path.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortalResponse {
    Success(String),
    Canceled,
    Failed(String),
}

fn parse_response_code(line: &str) -> Option<i32> {
    let idx = line.find("uint32")?;
    let rest = line[idx + "uint32".len()..].trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn parse_uri_field(line: &str) -> Option<String> {
    let idx = line.find("'uri'")?;
    let rest = &line[idx + "'uri'".len()..];
    let lt = rest.find('<')?;
    let rest = &rest[lt + 1..];
    let start = rest.find('\'')? + 1;
    let rest = &rest[start..];
    let end = rest.find('\'')?;
    Some(rest[..end].to_string())
}

pub fn parse_portal_response(line: &str) -> Option<PortalResponse> {
    if !line.contains(PORTAL_RESPONSE_SIGNAL) {
        return None;
    }
    let Some(code) = parse_response_code(line) else {
        return Some(PortalResponse::Failed("无法解析 portal 响应码".into()));
    };
    match code {
        0 => match parse_uri_field(line) {
            Some(uri) => Some(PortalResponse::Success(uri)),
            None => Some(PortalResponse::Failed("portal 响应缺少 uri".into())),
        },
        1 => Some(PortalResponse::Canceled),
        other => Some(PortalResponse::Failed(format!("portal 返回错误码 {other}"))),
    }
}

fn percent_decode(input: &str) -> Result<String> {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(SnapreadError::Parse("URI 百分号转义不完整".into()));
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                .map_err(|_| SnapreadError::Parse("URI 百分号转义非法".into()))?;
            let value = u8::from_str_radix(hex, 16)
                .map_err(|_| SnapreadError::Parse(format!("URI 百分号转义非法: %{hex}")))?;
            output.push(value);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).map_err(|_| SnapreadError::Parse("URI 解码后不是合法 UTF-8".into()))
}

pub fn uri_to_path(uri: &str) -> Result<PathBuf> {
    let rest = uri
        .strip_prefix("file://")
        .ok_or_else(|| SnapreadError::Parse(format!("portal 返回非 file URI: {uri}")))?;
    let path_part = if let Some(stripped) = rest.strip_prefix("localhost") {
        stripped
    } else if rest.starts_with('/') {
        rest
    } else {
        return Err(SnapreadError::Parse(format!(
            "portal 返回的 file URI 非法: {uri}"
        )));
    };
    if !path_part.starts_with('/') {
        return Err(SnapreadError::Parse(format!(
            "portal 返回的 file URI 不是绝对路径: {uri}"
        )));
    }
    Ok(PathBuf::from(percent_decode(path_part)?))
}

fn make_handle_token() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    format!("snapread_{}_{}", std::process::id(), millis)
}

pub trait PortalTransport: Send + Sync {
    fn screenshot(&self, timeout_ms: u64) -> Result<String>;
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn remaining_time(deadline: Instant) -> Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|duration| !duration.is_zero())
        .ok_or_else(|| SnapreadError::Timeout("portal 截图超时".into()))
}

pub struct GdbusPortalTransport;

impl PortalTransport for GdbusPortalTransport {
    fn screenshot(&self, timeout_ms: u64) -> Result<String> {
        let token = make_handle_token();
        let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1));

        let mut child = Command::new("gdbus")
            .args(gdbus_monitor_args())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| SnapreadError::Backend(format!("无法启动 gdbus monitor: {err}")))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| SnapreadError::Backend("gdbus monitor 无 stdout".into()))?;
        let _monitor = ChildGuard(child);
        let (tx, rx) = mpsc::channel::<String>();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else {
                    break;
                };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });

        let connect_wait = remaining_time(deadline)?.min(Duration::from_millis(300));
        match rx.recv_timeout(connect_wait) {
            Ok(_) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err(SnapreadError::Backend(
                    "gdbus monitor 已退出，无法监听 portal 响应".into(),
                ));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }

        let call_timeout_ms = remaining_time(deadline)?.as_millis().max(1) as u64;
        let call_spec = build_gdbus_call_spec(&token, call_timeout_ms);
        let call_output = run_command(&call_spec)?;
        if call_output.timed_out {
            return Err(SnapreadError::Timeout(format!(
                "portal Screenshot 调用超时（{} ms）",
                timeout_ms
            )));
        }
        if !call_output.success() {
            let detail = if !call_output.stderr.trim().is_empty() {
                &call_output.stderr
            } else {
                &call_output.stdout
            };
            return Err(SnapreadError::Backend(format!(
                "portal Screenshot 调用失败（退出码 {:?}）: {}",
                call_output.status_code,
                truncate_text(detail, 300)
            )));
        }
        let request_path = parse_gdbus_handle_path(&call_output.stdout)?;

        loop {
            let remaining = remaining_time(deadline)?;
            match rx.recv_timeout(remaining) {
                Ok(line) => {
                    if !line.contains(&request_path) {
                        continue;
                    }
                    let Some(response) = parse_portal_response(&line) else {
                        continue;
                    };
                    return match response {
                        PortalResponse::Success(uri) => Ok(uri),
                        PortalResponse::Canceled => Err(SnapreadError::Canceled(
                            "portal 截图被用户取消或拒绝".into(),
                        )),
                        PortalResponse::Failed(message) => Err(SnapreadError::Backend(format!(
                            "portal 截图失败: {message}"
                        ))),
                    };
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err(SnapreadError::Timeout(format!(
                        "portal 截图超时（{} ms）",
                        timeout_ms
                    )));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(SnapreadError::Backend(
                        "gdbus monitor 提前退出，未收到 portal 响应".into(),
                    ));
                }
            }
        }
    }
}

pub fn capabilities_for(available: bool) -> Capabilities {
    Capabilities {
        available,
        region: true,
        window: false,
        full: true,
        scroll: false,
        host_annotate: false,
    }
}

pub struct PortalCapture {
    timeout_ms: u64,
    transport: Box<dyn PortalTransport>,
    probe_runner: Box<dyn CommandRunner>,
}

impl PortalCapture {
    pub fn new(timeout_ms: u64) -> Self {
        Self {
            timeout_ms,
            transport: Box::new(GdbusPortalTransport),
            probe_runner: Box::new(RealRunner),
        }
    }

    pub fn with_transport(mut self, transport: Box<dyn PortalTransport>) -> Self {
        self.transport = transport;
        self
    }

    pub fn with_probe_runner(mut self, runner: Box<dyn CommandRunner>) -> Self {
        self.probe_runner = runner;
        self
    }
}

impl CaptureBackend for PortalCapture {
    fn name(&self) -> &str {
        "portal"
    }

    fn probe(&self) -> Capabilities {
        let available = self
            .probe_runner
            .run(&build_gdbus_introspect_spec(5_000))
            .map(|output| output.success() && output.stdout.contains(PORTAL_SCREENSHOT_INTERFACE))
            .unwrap_or(false);
        capabilities_for(available)
    }

    fn capture(&self, req: &CaptureRequest) -> Result<CaptureOutput> {
        if req.annotate {
            return Err(SnapreadError::Unavailable(
                "capture-portal 不支持宿主标注".into(),
            ));
        }
        if !matches!(req.mode, CaptureMode::Region | CaptureMode::Full) {
            return Err(SnapreadError::Unavailable(format!(
                "capture-portal 不支持抓图模式 {}",
                req.mode.as_str()
            )));
        }
        std::fs::create_dir_all(&req.dir).map_err(|err| {
            SnapreadError::io(format!("创建截图目录失败: {}", req.dir.display()), err)
        })?;
        let uri = self.transport.screenshot(self.timeout_ms)?;
        let source = uri_to_path(&uri)?;
        if !source.is_file() {
            return Err(SnapreadError::Backend(format!(
                "portal 截图文件不存在: {}",
                source.display()
            )));
        }
        let out_path = req.dir.join(&req.filename);
        if source != out_path {
            std::fs::copy(&source, &out_path).map_err(|err| {
                SnapreadError::io(format!("复制 portal 截图失败: {}", out_path.display()), err)
            })?;
        }
        if !out_path.is_file() {
            return Err(SnapreadError::Backend(format!(
                "portal 截图未写入输出文件: {}",
                out_path.display()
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
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct StubTransport {
        result: std::result::Result<String, SnapreadError>,
        calls: Arc<AtomicUsize>,
    }

    impl PortalTransport for StubTransport {
        fn screenshot(&self, _timeout_ms: u64) -> Result<String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            match &self.result {
                Ok(uri) => Ok(uri.clone()),
                Err(SnapreadError::Canceled(message)) => {
                    Err(SnapreadError::Canceled(message.clone()))
                }
                Err(SnapreadError::Timeout(message)) => {
                    Err(SnapreadError::Timeout(message.clone()))
                }
                Err(other) => Err(SnapreadError::Backend(other.message())),
            }
        }
    }

    struct ProbeRunner {
        status: Option<i32>,
        stdout: String,
    }

    impl CommandRunner for ProbeRunner {
        fn run(&self, _spec: &CommandSpec) -> Result<ProcessOutput> {
            Ok(ProcessOutput {
                status_code: self.status,
                stdout: self.stdout.clone(),
                stderr: String::new(),
                timed_out: false,
            })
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

    #[test]
    fn command_construction_uses_interactive_screenshot() {
        let spec = build_gdbus_call_spec("snapread_1_2", 1234);
        assert_eq!(spec.program, "gdbus");
        assert_eq!(spec.timeout_ms, 1234);
        assert_eq!(spec.args[0], "call");
        assert!(spec.args.contains(&"--session".to_string()));
        assert!(spec.args.contains(&PORTAL_DEST.to_string()));
        assert!(spec.args.contains(&PORTAL_OBJECT_PATH.to_string()));
        assert!(spec.args.contains(&PORTAL_SCREENSHOT_METHOD.to_string()));
        let options = spec.args.last().unwrap();
        assert!(options.contains("'handle_token': <'snapread_1_2'>"));
        assert!(options.contains("'interactive': <true>"));
        assert_eq!(spec.args[spec.args.len() - 2], "''");

        let monitor = build_gdbus_monitor_spec(1000);
        assert_eq!(monitor.program, "gdbus");
        assert_eq!(
            monitor.args,
            vec!["monitor", "--session", "--dest", PORTAL_DEST]
        );

        let introspect = build_gdbus_introspect_spec(1000);
        assert_eq!(introspect.program, "gdbus");
        assert_eq!(
            introspect.args,
            vec![
                "introspect",
                "--session",
                "--dest",
                PORTAL_DEST,
                "--object-path",
                PORTAL_OBJECT_PATH
            ]
        );
    }

    #[test]
    fn parse_handle_and_response() {
        let handle = parse_gdbus_handle_path(
            "(objectpath '/org/freedesktop/portal/desktop/request/1_2/tok',)\n",
        )
        .unwrap();
        assert_eq!(handle, "/org/freedesktop/portal/desktop/request/1_2/tok");
        assert!(parse_gdbus_handle_path("garbage").is_err());

        let line = "/org/freedesktop/portal/desktop/request/1_2/tok: org.freedesktop.portal.Request.Response (uint32 0, {'uri': <'file:///tmp/shot%201.png'>})";
        assert_eq!(
            parse_portal_response(line),
            Some(PortalResponse::Success("file:///tmp/shot%201.png".into()))
        );
        let canceled = "/path: org.freedesktop.portal.Request.Response (uint32 1, {})";
        assert_eq!(
            parse_portal_response(canceled),
            Some(PortalResponse::Canceled)
        );
        let failed = "/path: org.freedesktop.portal.Request.Response (uint32 2, {})";
        assert!(matches!(
            parse_portal_response(failed),
            Some(PortalResponse::Failed(_))
        ));
        assert_eq!(
            parse_portal_response("Monitoring signals from all objects"),
            None
        );
        let no_uri = "/path: org.freedesktop.portal.Request.Response (uint32 0, {})";
        assert!(matches!(
            parse_portal_response(no_uri),
            Some(PortalResponse::Failed(_))
        ));
    }

    #[test]
    fn uri_to_path_decodes_file_uri() {
        assert_eq!(
            uri_to_path("file:///tmp/shot.png").unwrap(),
            PathBuf::from("/tmp/shot.png")
        );
        assert_eq!(
            uri_to_path("file:///tmp/shot%20one.png").unwrap(),
            PathBuf::from("/tmp/shot one.png")
        );
        assert_eq!(
            uri_to_path("file://localhost/tmp/shot.png").unwrap(),
            PathBuf::from("/tmp/shot.png")
        );
        assert!(uri_to_path("http://example.test/a.png").is_err());
        assert!(uri_to_path("file:///tmp/%zz.png").is_err());
        assert!(uri_to_path("file:///tmp/%2.png").is_err());
    }

    #[test]
    fn capture_copies_uri_file_to_output() {
        let dir = test_dir("portal-copy");
        let source = dir.join("source.png");
        std::fs::write(&source, b"portal-png").unwrap();
        let out_dir = dir.join("out");
        let out = out_dir.join("probe.png");
        let calls = Arc::new(AtomicUsize::new(0));
        let transport = StubTransport {
            result: Ok(format!("file://{}", source.display())),
            calls: calls.clone(),
        };
        let backend = PortalCapture::new(1000).with_transport(Box::new(transport));
        let result = backend
            .capture(&request(out_dir.clone(), CaptureMode::Region, false))
            .unwrap();
        assert_eq!(result.path, out);
        assert!(!result.annotated);
        assert_eq!(std::fs::read(&out).unwrap(), b"portal-png");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cancel_and_timeout_and_missing_file_map_to_expected_errors() {
        let dir = test_dir("portal-errors");
        let calls = Arc::new(AtomicUsize::new(0));
        let canceled = PortalCapture::new(1000).with_transport(Box::new(StubTransport {
            result: Err(SnapreadError::Canceled("denied".into())),
            calls: calls.clone(),
        }));
        let err = canceled
            .capture(&request(dir.clone(), CaptureMode::Region, false))
            .unwrap_err();
        assert_eq!(err.exit_code(), snapread_core::ExitCode::Canceled);

        let timeout = PortalCapture::new(1000).with_transport(Box::new(StubTransport {
            result: Err(SnapreadError::Timeout("slow".into())),
            calls: calls.clone(),
        }));
        let err = timeout
            .capture(&request(dir.clone(), CaptureMode::Region, false))
            .unwrap_err();
        assert!(matches!(err, SnapreadError::Timeout(_)));

        let missing = PortalCapture::new(1000).with_transport(Box::new(StubTransport {
            result: Ok("file:///nonexistent/snapread-missing.png".into()),
            calls: calls.clone(),
        }));
        let err = missing
            .capture(&request(dir.clone(), CaptureMode::Region, false))
            .unwrap_err();
        assert_eq!(err.exit_code(), snapread_core::ExitCode::Failure);

        let unsupported = PortalCapture::new(1000).with_transport(Box::new(StubTransport {
            result: Ok(String::new()),
            calls,
        }));
        let err = unsupported
            .capture(&request(dir.clone(), CaptureMode::Window, false))
            .unwrap_err();
        assert!(matches!(err, SnapreadError::Unavailable(_)));
        let err = unsupported
            .capture(&request(dir.clone(), CaptureMode::Region, true))
            .unwrap_err();
        assert!(matches!(err, SnapreadError::Unavailable(_)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn probe_checks_portal_screenshot_interface() {
        let backend = PortalCapture::new(1000).with_probe_runner(Box::new(ProbeRunner {
            status: Some(0),
            stdout: format!("interface {PORTAL_SCREENSHOT_INTERFACE} {{"),
        }));
        let caps = backend.probe();
        assert!(caps.available && caps.region && caps.full);
        assert!(!caps.window && !caps.scroll && !caps.host_annotate);

        let backend = PortalCapture::new(1000).with_probe_runner(Box::new(ProbeRunner {
            status: Some(0),
            stdout: "interface org.example.Other {}".into(),
        }));
        assert!(!backend.probe().available);

        let backend = PortalCapture::new(1000).with_probe_runner(Box::new(ProbeRunner {
            status: Some(1),
            stdout: format!("interface {PORTAL_SCREENSHOT_INTERFACE} {{"),
        }));
        assert!(!backend.probe().available);
    }
}
