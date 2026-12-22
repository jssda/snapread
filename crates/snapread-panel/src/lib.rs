pub mod backend;
pub mod clipboard;
pub mod logic;
pub mod state;
mod ui;

pub use backend::{resolve_backend, PanelEnv, ResolvedPanelBackend};
pub use state::{load_state, save_state, PanelState, StateFile};
pub use ui::GtkPanel;
