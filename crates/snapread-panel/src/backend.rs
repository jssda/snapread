use snapread_core::config::PanelBackend;
use snapread_core::{Result, SnapreadError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedPanelBackend {
    GtkLayer,
    GtkWindow,
    None,
}

impl ResolvedPanelBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GtkLayer => "gtk_layer",
            Self::GtkWindow => "gtk_window",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelEnv {
    pub wayland_display: bool,
    pub display: bool,
    pub gnome: bool,
    pub layer_shell_supported: bool,
}

impl PanelEnv {
    pub fn detect() -> Self {
        let wayland_display = env_non_empty("WAYLAND_DISPLAY");
        let display = env_non_empty("DISPLAY");
        let gnome = std::env::var("XDG_CURRENT_DESKTOP")
            .map(|value| value.to_ascii_uppercase().contains("GNOME"))
            .unwrap_or(false);
        // 运行时 show 会在 GTK 初始化后用 gtk4_layer_shell::is_supported 再确认一次。
        let layer_shell_supported = cfg!(target_os = "linux") && wayland_display && !gnome;
        Self {
            wayland_display,
            display,
            gnome,
            layer_shell_supported,
        }
    }
}

fn env_non_empty(name: &str) -> bool {
    std::env::var(name)
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
}

pub fn resolve_backend(configured: PanelBackend, env: &PanelEnv) -> Result<ResolvedPanelBackend> {
    let has_display = env.wayland_display || env.display;
    let layer_available = env.wayland_display && !env.gnome && env.layer_shell_supported;
    match configured {
        PanelBackend::None => Ok(ResolvedPanelBackend::None),
        PanelBackend::GtkWindow => {
            if has_display {
                Ok(ResolvedPanelBackend::GtkWindow)
            } else {
                Err(SnapreadError::Unavailable(
                    "没有可用的图形显示（WAYLAND_DISPLAY/DISPLAY 均未设置）".into(),
                ))
            }
        }
        PanelBackend::GtkLayer => {
            if layer_available {
                Ok(ResolvedPanelBackend::GtkLayer)
            } else if has_display {
                Ok(ResolvedPanelBackend::GtkWindow)
            } else {
                Err(SnapreadError::Unavailable(
                    "没有可用的图形显示（WAYLAND_DISPLAY/DISPLAY 均未设置）".into(),
                ))
            }
        }
        PanelBackend::Auto => {
            if layer_available {
                Ok(ResolvedPanelBackend::GtkLayer)
            } else if has_display {
                Ok(ResolvedPanelBackend::GtkWindow)
            } else {
                Ok(ResolvedPanelBackend::None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(
        wayland_display: bool,
        display: bool,
        gnome: bool,
        layer_shell_supported: bool,
    ) -> PanelEnv {
        PanelEnv {
            wayland_display,
            display,
            gnome,
            layer_shell_supported,
        }
    }

    #[test]
    fn auto_selects_layer_on_wlroots_wayland() {
        let env = env(true, false, false, true);
        assert_eq!(
            resolve_backend(PanelBackend::Auto, &env).unwrap(),
            ResolvedPanelBackend::GtkLayer
        );
        assert_eq!(
            resolve_backend(PanelBackend::GtkLayer, &env).unwrap(),
            ResolvedPanelBackend::GtkLayer
        );
    }

    #[test]
    fn auto_degrades_to_window_on_gnome_or_x11_or_no_layer_shell() {
        let gnome = env(true, false, true, true);
        assert_eq!(
            resolve_backend(PanelBackend::Auto, &gnome).unwrap(),
            ResolvedPanelBackend::GtkWindow
        );
        assert_eq!(
            resolve_backend(PanelBackend::GtkLayer, &gnome).unwrap(),
            ResolvedPanelBackend::GtkWindow
        );
        let x11 = env(false, true, false, false);
        assert_eq!(
            resolve_backend(PanelBackend::Auto, &x11).unwrap(),
            ResolvedPanelBackend::GtkWindow
        );
        let no_layer = env(true, false, false, false);
        assert_eq!(
            resolve_backend(PanelBackend::Auto, &no_layer).unwrap(),
            ResolvedPanelBackend::GtkWindow
        );
    }

    #[test]
    fn no_display_and_explicit_none() {
        let headless = env(false, false, false, false);
        assert_eq!(
            resolve_backend(PanelBackend::Auto, &headless).unwrap(),
            ResolvedPanelBackend::None
        );
        assert_eq!(
            resolve_backend(PanelBackend::None, &env(true, true, false, true)).unwrap(),
            ResolvedPanelBackend::None
        );
        assert!(resolve_backend(PanelBackend::GtkWindow, &headless).is_err());
        assert!(resolve_backend(PanelBackend::GtkLayer, &headless).is_err());
    }

    #[test]
    fn explicit_window_keeps_window() {
        let env = env(true, false, false, true);
        assert_eq!(
            resolve_backend(PanelBackend::GtkWindow, &env).unwrap(),
            ResolvedPanelBackend::GtkWindow
        );
    }
}
