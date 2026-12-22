use crate::runner::{program_exists, truncate_text, CommandRunner, RealRunner};
use snapread_core::process::CommandSpec;
use snapread_core::template::{command_program, expand_template};
use snapread_core::traits::AnnotateBackend;
use snapread_core::{Result, SnapreadError};
use std::path::{Path, PathBuf};

pub const DEFAULT_ANNOTATE_TIMEOUT_MS: u64 = 120_000;

pub fn default_annotated_path(img: &Path) -> PathBuf {
    let stem = img
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "image".to_string());
    img.with_file_name(format!("{stem}-annotated.png"))
}

pub fn external_command_available(template: &str) -> bool {
    command_program(template)
        .map(|program| program_exists(&program).is_some())
        .unwrap_or(false)
}

pub fn build_external_args(
    template: &str,
    input: &Path,
    output: &Path,
) -> Result<(String, Vec<String>)> {
    let vars = vec![
        ("in", input.to_string_lossy().to_string()),
        ("out", output.to_string_lossy().to_string()),
    ];
    let mut args = expand_template(template, &vars)?;
    if args.is_empty() {
        return Err(SnapreadError::Config("标注命令模板为空".into()));
    }
    let program = args.remove(0);
    Ok((program, args))
}

pub struct ExternalAnnotate {
    template: String,
    timeout_ms: u64,
    output_override: Option<PathBuf>,
    runner: Box<dyn CommandRunner>,
}

impl ExternalAnnotate {
    pub fn new(template: impl Into<String>, timeout_ms: u64) -> Self {
        Self {
            template: template.into(),
            timeout_ms,
            output_override: None,
            runner: Box::new(RealRunner),
        }
    }

    pub fn with_output(template: impl Into<String>, timeout_ms: u64, output: PathBuf) -> Self {
        Self {
            template: template.into(),
            timeout_ms,
            output_override: Some(output),
            runner: Box::new(RealRunner),
        }
    }

    pub fn with_runner(mut self, runner: Box<dyn CommandRunner>) -> Self {
        self.runner = runner;
        self
    }
}

impl AnnotateBackend for ExternalAnnotate {
    fn name(&self) -> &str {
        "external"
    }

    fn annotate(&self, img: &Path) -> Result<PathBuf> {
        if !img.is_file() {
            return Err(SnapreadError::Config(format!(
                "输入图片不存在: {}",
                img.display()
            )));
        }
        let output = self
            .output_override
            .clone()
            .unwrap_or_else(|| default_annotated_path(img));
        let (program, args) = build_external_args(&self.template, img, &output)?;
        let spec = CommandSpec::new(program, args, self.timeout_ms);
        let result = self.runner.run(&spec)?;
        if result.timed_out {
            return Err(SnapreadError::Timeout(format!(
                "外部标注命令超时（{} ms）",
                self.timeout_ms
            )));
        }
        if result.status_code != Some(0) {
            let detail = if !result.stderr.trim().is_empty() {
                &result.stderr
            } else {
                &result.stdout
            };
            return Err(SnapreadError::Backend(format!(
                "外部标注命令失败（退出码 {:?}）: {}",
                result.status_code,
                truncate_text(detail, 300)
            )));
        }
        if !output.is_file() {
            return Err(SnapreadError::Backend(format!(
                "外部标注命令未生成输出文件: {}",
                output.display()
            )));
        }
        Ok(output)
    }
}

pub struct BuiltinAnnotate;

impl AnnotateBackend for BuiltinAnnotate {
    fn name(&self) -> &str {
        "builtin"
    }

    fn annotate(&self, _img: &Path) -> Result<PathBuf> {
        Err(SnapreadError::Unavailable(
            "builtin 标注后端尚未实现（M4）".into(),
        ))
    }
}

pub struct UnavailableAnnotate {
    name: &'static str,
    message: String,
}

impl UnavailableAnnotate {
    pub fn new(name: &'static str, message: impl Into<String>) -> Self {
        Self {
            name,
            message: message.into(),
        }
    }
}

impl AnnotateBackend for UnavailableAnnotate {
    fn name(&self) -> &str {
        self.name
    }

    fn annotate(&self, _img: &Path) -> Result<PathBuf> {
        Err(SnapreadError::Unavailable(self.message.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use snapread_core::process::ProcessOutput;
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
        create: Option<PathBuf>,
        stderr: String,
    }

    impl CommandRunner for StubRunner {
        fn run(&self, spec: &CommandSpec) -> Result<ProcessOutput> {
            self.calls.lock().unwrap().push(spec.clone());
            if let Some(path) = &self.create {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(path, b"annotated").unwrap();
            }
            Ok(ProcessOutput {
                status_code: self.status,
                stdout: String::new(),
                stderr: self.stderr.clone(),
                timed_out: self.timed_out,
            })
        }
    }

    #[test]
    fn default_output_path_derives_from_input() {
        assert_eq!(
            default_annotated_path(Path::new("/tmp/a/shot.png")),
            PathBuf::from("/tmp/a/shot-annotated.png")
        );
    }

    #[test]
    fn build_external_args_expands_placeholders() {
        let (program, args) = build_external_args(
            "satty --filename {in} --output-filename {out} --fullscreen",
            Path::new("/tmp/in.png"),
            Path::new("/tmp/out.png"),
        )
        .unwrap();
        assert_eq!(program, "satty");
        assert_eq!(
            args,
            vec![
                "--filename",
                "/tmp/in.png",
                "--output-filename",
                "/tmp/out.png",
                "--fullscreen"
            ]
        );
    }

    #[test]
    fn external_annotate_success() {
        let dir = test_dir("annotate-ok");
        let input = dir.join("in.png");
        std::fs::write(&input, b"x").unwrap();
        let output = dir.join("out.png");
        let calls = Arc::new(Mutex::new(Vec::new()));
        let runner = StubRunner {
            calls: calls.clone(),
            status: Some(0),
            timed_out: false,
            create: Some(output.clone()),
            stderr: String::new(),
        };
        let backend = ExternalAnnotate::with_output("fake {in} {out}", 1000, output.clone())
            .with_runner(Box::new(runner));
        let result = backend.annotate(&input).unwrap();
        assert_eq!(result, output);
        assert_eq!(
            calls.lock().unwrap()[0].args,
            vec![
                input.to_string_lossy().to_string(),
                output.to_string_lossy().to_string()
            ]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn external_annotate_failures() {
        let dir = test_dir("annotate-fail");
        let input = dir.join("in.png");
        std::fs::write(&input, b"x").unwrap();
        let output = dir.join("out.png");

        let no_file = ExternalAnnotate::with_output("fake {in} {out}", 1000, output.clone())
            .with_runner(Box::new(StubRunner {
                calls: Arc::new(Mutex::new(Vec::new())),
                status: Some(0),
                timed_out: false,
                create: None,
                stderr: String::new(),
            }));
        assert!(no_file.annotate(&input).is_err());

        let nonzero = ExternalAnnotate::with_output("fake {in} {out}", 1000, output.clone())
            .with_runner(Box::new(StubRunner {
                calls: Arc::new(Mutex::new(Vec::new())),
                status: Some(2),
                timed_out: false,
                create: Some(output.clone()),
                stderr: "bad".into(),
            }));
        assert!(nonzero.annotate(&input).is_err());

        let timeout = ExternalAnnotate::with_output("fake {in} {out}", 1000, output).with_runner(
            Box::new(StubRunner {
                calls: Arc::new(Mutex::new(Vec::new())),
                status: None,
                timed_out: true,
                create: None,
                stderr: String::new(),
            }),
        );
        assert!(matches!(
            timeout.annotate(&input),
            Err(SnapreadError::Timeout(_))
        ));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn builtin_returns_unavailable() {
        let err = BuiltinAnnotate
            .annotate(Path::new("/tmp/whatever.png"))
            .unwrap_err();
        assert!(matches!(err, SnapreadError::Unavailable(_)));
        assert_eq!(BuiltinAnnotate.name(), "builtin");
    }

    #[test]
    fn external_availability_checks_program() {
        assert!(external_command_available("sh -c echo"));
        assert!(!external_command_available(
            "snapread-no-such-annotator {in} {out}"
        ));
        assert!(!external_command_available(""));
    }
}
