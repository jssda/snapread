use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitCode {
    Success = 0,
    Failure = 1,
    Canceled = 2,
}

impl ExitCode {
    pub fn code(self) -> i32 {
        self as i32
    }
}

#[derive(Debug)]
pub enum SnapreadError {
    Canceled(String),
    Config(String),
    Unavailable(String),
    Timeout(String),
    Http(String),
    Parse(String),
    Io {
        context: String,
        source: std::io::Error,
    },
    Backend(String),
}

pub type Result<T> = std::result::Result<T, SnapreadError>;

impl SnapreadError {
    pub fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }

    pub fn exit_code(&self) -> ExitCode {
        match self {
            Self::Canceled(_) => ExitCode::Canceled,
            _ => ExitCode::Failure,
        }
    }

    pub fn message(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for SnapreadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Canceled(msg) => write!(f, "用户取消: {msg}"),
            Self::Config(msg) => write!(f, "配置错误: {msg}"),
            Self::Unavailable(msg) => write!(f, "不可用: {msg}"),
            Self::Timeout(msg) => write!(f, "超时: {msg}"),
            Self::Http(msg) => write!(f, "网络请求失败: {msg}"),
            Self::Parse(msg) => write!(f, "解析失败: {msg}"),
            Self::Io { context, source } => write!(f, "{context}: {source}"),
            Self::Backend(msg) => write!(f, "后端错误: {msg}"),
        }
    }
}

impl std::error::Error for SnapreadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_code_mapping() {
        assert_eq!(ExitCode::Success.code(), 0);
        assert_eq!(ExitCode::Failure.code(), 1);
        assert_eq!(ExitCode::Canceled.code(), 2);
        assert_eq!(
            SnapreadError::Canceled("esc".into()).exit_code(),
            ExitCode::Canceled
        );
        assert_eq!(
            SnapreadError::Config("bad".into()).exit_code(),
            ExitCode::Failure
        );
        assert_eq!(
            SnapreadError::Timeout("slow".into()).exit_code(),
            ExitCode::Failure
        );
        assert_eq!(
            SnapreadError::Backend("boom".into()).exit_code(),
            ExitCode::Failure
        );
    }

    #[test]
    fn error_display_contains_message() {
        let err = SnapreadError::Unavailable("缺少 dms".into());
        assert!(err.to_string().contains("缺少 dms"));
    }
}
