use crate::backend::{resolve_backend, PanelEnv, ResolvedPanelBackend};
use crate::clipboard;
use crate::logic::{
    clamp_position, copy_payload, drag_new_margin, margin_to_position, max_margin,
    pointer_on_monitor, position_to_margin, resolve_initial_position, CopyTarget, MonitorGeometry,
    PanelSize, Pointer, Position,
};
use crate::state::{apply_normal_window_size, load_state, save_state, StateFile};
use gtk4 as gtk;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, CssProvider, DropDown, EventControllerKey, GestureDrag, Label,
    Orientation, PolicyType, ScrolledWindow, Spinner, TextView, Window, WindowHandle,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use snapread_core::config::{env_state_path, is_supported_target_lang, PanelBackend, PanelConfig};
use snapread_core::i18n::{tr, Lang};
use snapread_core::model::{LangOption, PanelModel, PanelOutcome, RerunRequest};
use snapread_core::panel::{
    plan_for_request, PanelJob, PanelPhase, PanelStage, PanelUpdate, PanelViewState, PanelWorker,
    RerunPlan,
};
use snapread_core::traits::Panel;
use snapread_core::{Result, SnapreadError};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Once};
use std::time::Duration;

static THEME_INIT: Once = Once::new();

const UPDATE_POLL_MS: u64 = 40;
const PANEL_APP_ID: &str = "snapread";

#[derive(Debug, Clone)]
pub struct GtkPanel {
    configured: PanelBackend,
    remember_position: bool,
    state_path: PathBuf,
    lang: Lang,
}

impl GtkPanel {
    pub fn new(config: &PanelConfig, lang: Lang) -> Self {
        Self {
            configured: config.backend,
            remember_position: config.remember_position,
            state_path: env_state_path(),
            lang,
        }
    }

    pub fn with_state_path(mut self, path: PathBuf) -> Self {
        self.state_path = path;
        self
    }
}

impl Panel for GtkPanel {
    fn name(&self) -> &str {
        "gtk_panel"
    }

    fn show(&self, model: &PanelModel) -> Result<PanelOutcome> {
        run_panel(self, model, None)
    }

    fn show_live(
        &self,
        model: &PanelModel,
        image: &Path,
        updates: Receiver<PanelUpdate>,
        worker: Arc<dyn PanelWorker>,
    ) -> Result<PanelOutcome> {
        run_panel(
            self,
            model,
            Some(LivePanel {
                image: image.to_path_buf(),
                updates,
                worker,
            }),
        )
    }
}

struct LivePanel {
    image: PathBuf,
    updates: Receiver<PanelUpdate>,
    worker: Arc<dyn PanelWorker>,
}

struct PanelUiState {
    model: PanelModel,
    view: PanelViewState,
    active_job: Option<PanelJob>,
    image: PathBuf,
}

impl PanelUiState {
    fn new(model: &PanelModel, image: PathBuf) -> Self {
        Self {
            model: model.clone(),
            view: PanelViewState::from_model(model),
            active_job: None,
            image,
        }
    }

    fn apply_update(&mut self, update: PanelUpdate) {
        let ocr_ready = matches!(
            update,
            PanelUpdate::OcrReady { .. } | PanelUpdate::OcrOnlyReady { .. }
        );
        let translation_ready = matches!(update, PanelUpdate::TranslationReady { .. });
        self.view.apply(update);
        self.model.original = self.view.original.clone();
        self.model.translation = self.view.translation.clone();
        self.model.error = self.view.error.clone();
        if ocr_ready {
            if let Some(job) = &self.active_job {
                self.model.ocr_engine = job.ocr_engine.clone();
            }
        }
        if translation_ready {
            if let Some(job) = &self.active_job {
                self.model.translate_engine = job.translate_engine.clone();
                self.model.target_lang = job.target_lang.clone();
            }
        }
    }

    fn begin_job(&mut self, job: PanelJob) {
        let plan = job.plan;
        self.view.begin_job(plan);
        self.model.original = self.view.original.clone();
        self.model.translation = None;
        self.model.error = None;
        self.active_job = Some(job);
    }
}

#[derive(Clone)]
struct PanelWidgets {
    lang: Lang,
    ocr_dropdown: DropDown,
    translate_dropdown: DropDown,
    lang_dropdown: DropDown,
    rerun_button: Button,
    retry_button: Button,
    bar: GtkBox,
    spinner: Spinner,
    bar_label: Label,
    original_view: TextView,
    translation_view: TextView,
    copy_original_button: Button,
    copy_translation_button: Button,
}

fn set_view_text(view: &TextView, text: &str) {
    let buffer = view.buffer();
    let current = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
    if current.as_str() != text {
        buffer.set_text(text);
    }
}

fn render_panel(widgets: &PanelWidgets, state: &PanelUiState) {
    let lang = widgets.lang;
    set_view_text(&widgets.original_view, &state.view.original);
    let translation_text = match state.view.translation_placeholder_key() {
        Some(key) => tr(lang, key).to_string(),
        None => state.view.translation.clone().unwrap_or_default(),
    };
    set_view_text(&widgets.translation_view, &translation_text);

    match state.view.phase {
        PanelPhase::Recognizing | PanelPhase::Translating => {
            widgets.bar.set_visible(true);
            widgets.spinner.set_visible(true);
            if !widgets.spinner.is_spinning() {
                widgets.spinner.start();
            }
            let key = state.view.status_key().unwrap_or("panel.loading");
            widgets.bar_label.set_text(tr(lang, key));
            widgets.retry_button.set_visible(false);
        }
        PanelPhase::Failed => {
            widgets.bar.set_visible(true);
            if widgets.spinner.is_spinning() {
                widgets.spinner.stop();
            }
            widgets.spinner.set_visible(false);
            let error = state.view.error.as_deref().unwrap_or("");
            widgets
                .bar_label
                .set_text(&format!("{}: {}", tr(lang, "panel.error"), error));
            widgets.retry_button.set_visible(true);
        }
        PanelPhase::Idle => {
            widgets.bar.set_visible(false);
            if widgets.spinner.is_spinning() {
                widgets.spinner.stop();
            }
            widgets.spinner.set_visible(false);
            widgets.retry_button.set_visible(false);
        }
    }

    let enabled = state.view.controls_enabled();
    widgets.ocr_dropdown.set_sensitive(enabled);
    widgets.translate_dropdown.set_sensitive(enabled);
    widgets.lang_dropdown.set_sensitive(enabled);
    widgets.rerun_button.set_sensitive(enabled);

    let copy_original = copy_payload(&state.model, CopyTarget::Original);
    let copy_translation = copy_payload(&state.model, CopyTarget::Translation);
    widgets
        .copy_original_button
        .set_sensitive(enabled && !copy_original.is_empty());
    widgets
        .copy_translation_button
        .set_sensitive(enabled && !copy_translation.is_empty());
}

fn ensure_gtk() -> Result<()> {
    if !gtk::is_initialized() {
        gtk::init().map_err(|err| SnapreadError::Unavailable(format!("GTK 初始化失败: {err}")))?;
    }
    // Wayland 下未设置 GtkApplication 时 app_id 取 GLib prgname，显式固定供合成器窗口规则匹配。
    glib::set_prgname(Some(PANEL_APP_ID));
    Ok(())
}

fn install_theme() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let provider = CssProvider::new();
    let mut css = String::from(
        ".snapread-titlebar { padding: 6px 8px; }\n\
         .snapread-title { font-weight: bold; }\n\
         .snapread-error { padding: 6px 8px; }\n\
         .snapread-section-title { font-weight: bold; }\n\
         .snapread-status { padding: 2px 8px; }\n",
    );
    if let Some(home) = std::env::var_os("HOME") {
        let path = PathBuf::from(home).join(".config/gtk-4.0/dank-colors.css");
        if path.is_file() {
            if let Ok(content) = std::fs::read_to_string(path) {
                css.push_str(&content);
            }
        }
    }
    provider.load_from_string(&css);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_USER,
    );
}

fn build_window(width: i32, height: i32, lang: Lang) -> Window {
    let window = Window::new();
    window.set_title(Some(tr(lang, "panel.title")));
    window.set_default_size(width, height);
    window.set_decorated(false);
    window.set_resizable(true);
    window
}

fn configure_layer_shell(window: &Window, monitor: Option<&gdk::Monitor>, x: i32, y: i32) {
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    window.set_namespace(Some("snapread-panel"));
    if let Some(monitor) = monitor {
        window.set_monitor(Some(monitor));
    }
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Left, true);
    window.set_anchor(Edge::Right, false);
    window.set_anchor(Edge::Bottom, false);
    window.set_margin(Edge::Left, x);
    window.set_margin(Edge::Top, y);
    window.set_exclusive_zone(0);
}

#[derive(Clone)]
struct PanelMonitor {
    monitor: Option<gdk::Monitor>,
    geometry: MonitorGeometry,
}

impl PanelMonitor {
    fn from_gdk(monitor: gdk::Monitor) -> Self {
        let geometry = monitor.geometry();
        Self {
            monitor: Some(monitor),
            geometry: MonitorGeometry::new(
                geometry.x(),
                geometry.y(),
                geometry.width(),
                geometry.height(),
            ),
        }
    }

    fn fallback() -> Self {
        Self {
            monitor: None,
            geometry: MonitorGeometry::new(0, 0, 1920, 1080),
        }
    }
}

fn focused_monitor() -> Option<gdk::Monitor> {
    let display = gdk::Display::default()?;
    if let Some(seat) = display.default_seat() {
        if let Some(pointer) = seat.pointer() {
            let (surface, _, _) = pointer.surface_at_position();
            if let Some(surface) = surface {
                if let Some(monitor) = display.monitor_at_surface(&surface) {
                    return Some(monitor);
                }
            }
        }
    }
    let monitors = display.monitors();
    monitors.item(0)?.downcast::<gdk::Monitor>().ok()
}

fn window_pointer_from_gesture(gesture: &GestureDrag) -> Option<Pointer> {
    let event = gesture
        .current_event()
        .or_else(|| gesture.last_event(None))?;
    let (x, y) = event.position()?;
    Some(Pointer::new(x, y))
}

fn build_engine_dropdown(values: &[String], current: &str) -> (DropDown, Vec<String>) {
    let mut codes = values.to_vec();
    if !codes.iter().any(|value| value == current) {
        codes.insert(0, current.to_string());
    }
    let labels: Vec<&str> = codes.iter().map(String::as_str).collect();
    let dropdown = DropDown::from_strings(&labels);
    let selected = codes.iter().position(|value| value == current).unwrap_or(0) as u32;
    dropdown.set_selected(selected);
    (dropdown, codes)
}

fn build_lang_dropdown(langs: &[LangOption], current: &str) -> (DropDown, Vec<String>) {
    let mut codes: Vec<String> = langs.iter().map(|lang| lang.code.clone()).collect();
    let mut labels: Vec<String> = langs
        .iter()
        .map(|lang| format!("{} ({})", lang.label, lang.code))
        .collect();
    if !codes.iter().any(|code| code == current) {
        codes.insert(0, current.to_string());
        labels.insert(0, current.to_string());
    }
    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let dropdown = DropDown::from_strings(&label_refs);
    let selected = codes.iter().position(|code| code == current).unwrap_or(0) as u32;
    dropdown.set_selected(selected);
    (dropdown, codes)
}

fn dropdown_value(dropdown: &DropDown, codes: &[String]) -> Option<String> {
    codes.get(dropdown.selected() as usize).cloned()
}

fn selected_text(view: &TextView) -> Option<String> {
    let buffer = view.buffer();
    let (start, end) = buffer.selection_bounds()?;
    let text = buffer.text(&start, &end, false).to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn settings_command(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    command
        .arg("settings")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

fn launch_settings_window() -> std::io::Result<std::process::Child> {
    let exe = std::env::current_exe()?;
    settings_command(&exe).spawn()
}

fn build_text_column(title: &str, text: &str) -> (GtkBox, TextView) {
    let column = GtkBox::new(Orientation::Vertical, 4);
    column.set_hexpand(true);
    column.set_vexpand(true);
    let title_label = Label::new(Some(title));
    title_label.set_xalign(0.0);
    title_label.set_css_classes(&["snapread-section-title"]);
    let view = TextView::new();
    view.set_editable(false);
    view.set_cursor_visible(true);
    view.set_wrap_mode(gtk::WrapMode::WordChar);
    view.set_monospace(false);
    view.set_hexpand(true);
    view.set_vexpand(true);
    view.buffer().set_text(text);
    let scrolled = ScrolledWindow::new();
    scrolled.set_policy(PolicyType::Automatic, PolicyType::Automatic);
    scrolled.set_child(Some(&view));
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    scrolled.set_min_content_height(240);
    column.append(&title_label);
    column.append(&scrolled);
    (column, view)
}

fn run_panel(
    panel: &GtkPanel,
    model: &PanelModel,
    live: Option<LivePanel>,
) -> Result<PanelOutcome> {
    ensure_gtk()?;
    let mut env = PanelEnv::detect();
    if panel.configured == PanelBackend::GtkLayer && env.wayland_display && !env.gnome {
        env.layer_shell_supported = gtk4_layer_shell::is_supported();
    } else {
        env.layer_shell_supported = false;
    }
    let resolved = resolve_backend(panel.configured, &env)?;
    if resolved == ResolvedPanelBackend::None {
        return Ok(PanelOutcome::Closed);
    }
    THEME_INIT.call_once(install_theme);

    let state_store = Rc::new(RefCell::new(if panel.remember_position {
        load_state(&panel.state_path)
    } else {
        StateFile::default()
    }));
    let (saved_width, saved_height) = {
        let store = state_store.borrow();
        (store.panel.width, store.panel.height)
    };
    let default_width = saved_width.unwrap_or(1100).max(400);
    let default_height = saved_height.unwrap_or(640).max(300);

    let mut use_layer = resolved == ResolvedPanelBackend::GtkLayer;
    let window = if use_layer {
        let candidate = build_window(default_width, default_height, panel.lang);
        candidate.init_layer_shell();
        if candidate.is_layer_window() {
            candidate
        } else {
            // 运行时 layer-shell 初始化失败时降级普通窗口。
            use_layer = false;
            build_window(default_width, default_height, panel.lang)
        }
    } else {
        build_window(default_width, default_height, panel.lang)
    };

    let layer_setup = if use_layer {
        let (saved_x, saved_y, saved_user_positioned) = {
            let store = state_store.borrow();
            (store.panel.x, store.panel.y, store.panel.user_positioned)
        };
        let panel_size = PanelSize::new(default_width, default_height);
        let monitor = focused_monitor()
            .map(PanelMonitor::from_gdk)
            .unwrap_or_else(PanelMonitor::fallback);
        let saved_position = if saved_user_positioned {
            match (saved_x, saved_y) {
                (Some(x), Some(y)) => Some(Position::new(x, y)),
                _ => None,
            }
        } else {
            None
        };
        let initial_position =
            resolve_initial_position(saved_position, monitor.geometry, panel_size);
        let initial_margin = position_to_margin(initial_position, monitor.geometry);
        configure_layer_shell(
            &window,
            monitor.monitor.as_ref(),
            initial_margin.x,
            initial_margin.y,
        );
        Some((monitor, panel_size, initial_margin))
    } else {
        None
    };

    let outcome: Rc<RefCell<Option<PanelOutcome>>> = Rc::new(RefCell::new(None));
    let main_loop = glib::MainLoop::new(None, false);

    let root = GtkBox::new(Orientation::Vertical, 8);
    root.set_margin_start(8);
    root.set_margin_end(8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);

    let header = GtkBox::new(Orientation::Horizontal, 8);
    header.set_css_classes(&["snapread-titlebar"]);
    let title_label = Label::new(Some(tr(panel.lang, "panel.title")));
    title_label.set_css_classes(&["snapread-title"]);
    title_label.set_hexpand(true);
    title_label.set_xalign(0.0);
    let close_button = Button::with_label(tr(panel.lang, "panel.close"));
    header.append(&title_label);
    header.append(&close_button);

    if use_layer {
        let (monitor, fallback_size, initial_margin) =
            layer_setup.expect("layer setup must exist when use_layer is true");
        let current_margin = Rc::new(Cell::new(initial_margin));
        let drag = GestureDrag::new();
        let drag_start_margin = Rc::new(Cell::new(initial_margin));
        let drag_start_pointer: Rc<Cell<Option<Pointer>>> = Rc::new(Cell::new(None));
        let drag_moved = Rc::new(Cell::new(false));
        {
            let drag_start_margin = drag_start_margin.clone();
            let drag_start_pointer = drag_start_pointer.clone();
            let drag_moved = drag_moved.clone();
            let current_margin = current_margin.clone();
            drag.connect_drag_begin(move |gesture, _, _| {
                drag_start_margin.set(current_margin.get());
                drag_start_pointer.set(
                    window_pointer_from_gesture(gesture)
                        .map(|pointer| pointer_on_monitor(current_margin.get(), pointer)),
                );
                drag_moved.set(false);
            });
        }
        {
            let drag_start_margin = drag_start_margin.clone();
            let drag_start_pointer = drag_start_pointer.clone();
            let drag_moved = drag_moved.clone();
            let current_margin = current_margin.clone();
            let window = window.clone();
            let monitor_geometry = monitor.geometry;
            drag.connect_drag_update(move |gesture, _, _| {
                let Some(pointer_in_window) = window_pointer_from_gesture(gesture) else {
                    return;
                };
                let Some(start_pointer) = drag_start_pointer.get() else {
                    return;
                };
                let width = window.width();
                let height = window.height();
                let size = if width > 0 && height > 0 {
                    PanelSize::new(width, height)
                } else {
                    fallback_size
                };
                let bounds = max_margin(monitor_geometry, size);
                let current_pointer = pointer_on_monitor(current_margin.get(), pointer_in_window);
                let next = drag_new_margin(
                    drag_start_margin.get(),
                    start_pointer,
                    current_pointer,
                    bounds,
                );
                if next != current_margin.get() {
                    drag_moved.set(true);
                }
                window.set_margin(Edge::Left, next.x);
                window.set_margin(Edge::Top, next.y);
                current_margin.set(next);
            });
        }
        {
            let current_margin = current_margin.clone();
            let drag_moved = drag_moved.clone();
            let state_store = state_store.clone();
            let state_path = panel.state_path.clone();
            let remember_position = panel.remember_position;
            let window = window.clone();
            let monitor_geometry = monitor.geometry;
            drag.connect_drag_end(move |_, _, _| {
                if !remember_position || !drag_moved.get() {
                    return;
                }
                let width = window.width();
                let height = window.height();
                let size = if width > 0 && height > 0 {
                    PanelSize::new(width, height)
                } else {
                    fallback_size
                };
                let raw = margin_to_position(current_margin.get(), monitor_geometry);
                let clamped = clamp_position(raw, size, monitor_geometry);
                let final_margin = position_to_margin(clamped, monitor_geometry);
                window.set_margin(Edge::Left, final_margin.x);
                window.set_margin(Edge::Top, final_margin.y);
                current_margin.set(final_margin);
                let mut store = state_store.borrow_mut();
                store.panel.x = Some(clamped.x);
                store.panel.y = Some(clamped.y);
                store.panel.user_positioned = true;
                let _ = save_state(&state_path, &store);
            });
        }
        title_label.add_controller(drag);
        root.append(&header);
    } else {
        let handle = WindowHandle::new();
        handle.set_child(Some(&header));
        root.append(&handle);
    }

    let controls = GtkBox::new(Orientation::Horizontal, 8);
    let (ocr_dropdown, ocr_codes) =
        build_engine_dropdown(&model.available_ocr_engines, &model.ocr_engine);
    let (translate_dropdown, translate_codes) =
        build_engine_dropdown(&model.available_translate_engines, &model.translate_engine);
    let (lang_dropdown, lang_codes) = build_lang_dropdown(&model.target_langs, &model.target_lang);
    let rerun_button = Button::with_label(tr(panel.lang, "panel.rerun"));
    let settings_button = Button::with_label(tr(panel.lang, "panel.settings"));
    controls.append(&Label::new(Some(tr(panel.lang, "panel.ocr_engine"))));
    controls.append(&ocr_dropdown);
    controls.append(&Label::new(Some(tr(panel.lang, "panel.translate_engine"))));
    controls.append(&translate_dropdown);
    controls.append(&Label::new(Some(tr(panel.lang, "panel.target_lang"))));
    controls.append(&lang_dropdown);
    controls.append(&rerun_button);
    controls.append(&settings_button);
    root.append(&controls);

    {
        let lang = panel.lang;
        settings_button.connect_clicked(move |_| {
            if let Err(err) = launch_settings_window() {
                eprintln!("{}: {err}", tr(lang, "panel.settings_failed"));
            }
        });
    }

    let make_rerun: Rc<dyn Fn() -> RerunRequest> = {
        let ocr_dropdown = ocr_dropdown.clone();
        let translate_dropdown = translate_dropdown.clone();
        let lang_dropdown = lang_dropdown.clone();
        let ocr_codes = ocr_codes.clone();
        let translate_codes = translate_codes.clone();
        let lang_codes = lang_codes.clone();
        Rc::new(move || RerunRequest {
            ocr_engine: dropdown_value(&ocr_dropdown, &ocr_codes),
            translate_engine: dropdown_value(&translate_dropdown, &translate_codes),
            target_lang: dropdown_value(&lang_dropdown, &lang_codes),
        })
    };

    let bar = GtkBox::new(Orientation::Horizontal, 8);
    bar.set_css_classes(&["snapread-error"]);
    let spinner = Spinner::new();
    let bar_label = Label::new(None);
    bar_label.set_hexpand(true);
    bar_label.set_xalign(0.0);
    let retry_button = Button::with_label(tr(panel.lang, "panel.retry"));
    bar.append(&spinner);
    bar.append(&bar_label);
    bar.append(&retry_button);
    root.append(&bar);

    let body = GtkBox::new(Orientation::Horizontal, 8);
    body.set_hexpand(true);
    body.set_vexpand(true);
    body.set_homogeneous(true);
    let (original_column, original_view) =
        build_text_column(tr(panel.lang, "panel.original"), &model.original);
    let (translation_column, translation_view) = build_text_column(
        tr(panel.lang, "panel.translation"),
        model.translation.as_deref().unwrap_or(""),
    );
    body.append(&original_column);
    body.append(&translation_column);
    root.append(&body);

    let bottom = GtkBox::new(Orientation::Horizontal, 8);
    let copy_original_button = Button::with_label(tr(panel.lang, "panel.copy_original"));
    let copy_translation_button = Button::with_label(tr(panel.lang, "panel.copy_translation"));
    let status_label = Label::new(None);
    status_label.set_css_classes(&["snapread-status"]);
    status_label.set_xalign(0.0);
    status_label.set_hexpand(true);
    status_label.set_visible(false);
    bottom.append(&copy_original_button);
    bottom.append(&copy_translation_button);
    bottom.append(&status_label);
    root.append(&bottom);

    let (live_updates, live_worker, live_image) = match live {
        Some(live) => (Some(live.updates), Some(live.worker), live.image),
        None => (None, None, PathBuf::new()),
    };
    let state = Rc::new(RefCell::new(PanelUiState::new(model, live_image)));
    let widgets = PanelWidgets {
        lang: panel.lang,
        ocr_dropdown: ocr_dropdown.clone(),
        translate_dropdown: translate_dropdown.clone(),
        lang_dropdown: lang_dropdown.clone(),
        rerun_button: rerun_button.clone(),
        retry_button: retry_button.clone(),
        bar: bar.clone(),
        spinner: spinner.clone(),
        bar_label: bar_label.clone(),
        original_view: original_view.clone(),
        translation_view: translation_view.clone(),
        copy_original_button: copy_original_button.clone(),
        copy_translation_button: copy_translation_button.clone(),
    };
    render_panel(&widgets, &state.borrow());

    let connect_copy = |button: &Button, target: CopyTarget| {
        let state = state.clone();
        let outcome = outcome.clone();
        let main_loop = main_loop.clone();
        let status_label = status_label.clone();
        let lang = panel.lang;
        button.connect_clicked(move |_| {
            let text = {
                let current = state.borrow();
                if current.view.is_busy() {
                    return;
                }
                copy_payload(&current.model, target)
            };
            if text.is_empty() {
                return;
            }
            match clipboard::write_clipboard(&text) {
                Ok(()) => {
                    let value = match target {
                        CopyTarget::Original => PanelOutcome::CopiedOriginal,
                        CopyTarget::Translation => PanelOutcome::CopiedTranslation,
                    };
                    *outcome.borrow_mut() = Some(value);
                    main_loop.quit();
                }
                Err(err) => {
                    status_label.set_text(&format!("{}: {err}", tr(lang, "panel.copy_failed")));
                    status_label.set_visible(true);
                }
            }
        });
    };
    connect_copy(&copy_original_button, CopyTarget::Original);
    connect_copy(&copy_translation_button, CopyTarget::Translation);

    let trigger_live: Option<Rc<dyn Fn()>> = live_worker.map(|worker| {
        let state = state.clone();
        let widgets = widgets.clone();
        let make_rerun = make_rerun.clone();
        let trigger: Rc<dyn Fn()> = Rc::new(move || {
            if state.borrow().view.is_busy() {
                return;
            }
            let request = make_rerun();
            if let Some(lang_code) = &request.target_lang {
                if !is_supported_target_lang(lang_code) {
                    let mut current = state.borrow_mut();
                    current.view.apply(PanelUpdate::Failed {
                        stage: PanelStage::Translate,
                        error: format!("不支持的目标语言 {lang_code}"),
                    });
                    current.model.error = current.view.error.clone();
                    render_panel(&widgets, &current);
                    return;
                }
            }
            let (plan, image, original, ocr_engine, translate_engine, target_lang) = {
                let current = state.borrow();
                let plan = plan_for_request(&current.model, &request);
                (
                    plan,
                    current.image.clone(),
                    current.view.original.clone(),
                    request
                        .ocr_engine
                        .clone()
                        .unwrap_or_else(|| current.model.ocr_engine.clone()),
                    request
                        .translate_engine
                        .clone()
                        .unwrap_or_else(|| current.model.translate_engine.clone()),
                    request
                        .target_lang
                        .clone()
                        .unwrap_or_else(|| current.model.target_lang.clone()),
                )
            };
            let job = match plan {
                RerunPlan::TranslateOnly => PanelJob::translate_only(
                    image,
                    original,
                    ocr_engine,
                    translate_engine,
                    target_lang,
                ),
                RerunPlan::OcrAndTranslate => {
                    PanelJob::ocr_and_translate(image, ocr_engine, translate_engine, target_lang)
                }
                RerunPlan::OcrOnly => {
                    PanelJob::ocr_only(image, ocr_engine, translate_engine, target_lang)
                }
            };
            {
                let mut current = state.borrow_mut();
                current.begin_job(job.clone());
                render_panel(&widgets, &current);
            }
            worker.start(job);
        });
        trigger
    });

    match &trigger_live {
        Some(trigger) => {
            let trigger_rerun = trigger.clone();
            rerun_button.connect_clicked(move |_| trigger_rerun());
            let trigger_retry = trigger.clone();
            retry_button.connect_clicked(move |_| trigger_retry());
            let trigger_ocr = trigger.clone();
            ocr_dropdown.connect_selected_notify(move |_| trigger_ocr());
            let trigger_translate = trigger.clone();
            translate_dropdown.connect_selected_notify(move |_| trigger_translate());
            let trigger_lang = trigger.clone();
            lang_dropdown.connect_selected_notify(move |_| trigger_lang());
        }
        None => {
            {
                let outcome = outcome.clone();
                let main_loop = main_loop.clone();
                let make_rerun = make_rerun.clone();
                rerun_button.connect_clicked(move |_| {
                    *outcome.borrow_mut() = Some(PanelOutcome::Rerun(make_rerun()));
                    main_loop.quit();
                });
            }
            {
                let outcome = outcome.clone();
                let main_loop = main_loop.clone();
                let make_rerun = make_rerun.clone();
                retry_button.connect_clicked(move |_| {
                    *outcome.borrow_mut() = Some(PanelOutcome::Rerun(make_rerun()));
                    main_loop.quit();
                });
            }
        }
    }

    {
        let outcome = outcome.clone();
        let main_loop = main_loop.clone();
        close_button.connect_clicked(move |_| {
            *outcome.borrow_mut() = Some(PanelOutcome::Closed);
            main_loop.quit();
        });
    }
    {
        let outcome = outcome.clone();
        let main_loop = main_loop.clone();
        window.connect_close_request(move |_| {
            if outcome.borrow().is_none() {
                *outcome.borrow_mut() = Some(PanelOutcome::Closed);
            }
            main_loop.quit();
            glib::Propagation::Stop
        });
    }

    let key_controller = EventControllerKey::new();
    {
        let original_view = original_view.clone();
        let translation_view = translation_view.clone();
        let window = window.clone();
        let outcome = outcome.clone();
        let main_loop = main_loop.clone();
        let status_label = status_label.clone();
        let lang = panel.lang;
        key_controller.connect_key_pressed(move |_, keyval, _, state| {
            if keyval == gdk::Key::Escape {
                *outcome.borrow_mut() = Some(PanelOutcome::Closed);
                main_loop.quit();
                return glib::Propagation::Stop;
            }
            if state.contains(gdk::ModifierType::CONTROL_MASK)
                && keyval
                    .to_unicode()
                    .map(|ch| ch.eq_ignore_ascii_case(&'c'))
                    .unwrap_or(false)
            {
                let focused = gtk::prelude::RootExt::focus(&window);
                let selected = if focused.as_ref()
                    == Some(original_view.upcast_ref::<gtk::Widget>())
                {
                    selected_text(&original_view)
                } else if focused.as_ref() == Some(translation_view.upcast_ref::<gtk::Widget>()) {
                    selected_text(&translation_view)
                } else {
                    selected_text(&original_view).or_else(|| selected_text(&translation_view))
                };
                if let Some(text) = selected {
                    if let Err(err) = clipboard::write_clipboard(&text) {
                        status_label.set_text(&format!("{}: {err}", tr(lang, "panel.copy_failed")));
                        status_label.set_visible(true);
                    }
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(key_controller);

    let timer_done = Rc::new(Cell::new(false));
    let timer_id: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    if let Some(updates) = live_updates {
        let state = state.clone();
        let widgets = widgets.clone();
        let timer_done = timer_done.clone();
        let source_id = glib::timeout_add_local(Duration::from_millis(UPDATE_POLL_MS), move || {
            let mut applied = false;
            loop {
                match updates.try_recv() {
                    Ok(update) => {
                        state.borrow_mut().apply_update(update);
                        applied = true;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if applied {
                            let current = state.borrow();
                            render_panel(&widgets, &current);
                        }
                        timer_done.set(true);
                        return glib::ControlFlow::Break;
                    }
                }
            }
            if applied {
                let current = state.borrow();
                render_panel(&widgets, &current);
            }
            glib::ControlFlow::Continue
        });
        *timer_id.borrow_mut() = Some(source_id);
    }

    window.set_child(Some(&root));
    window.present();
    main_loop.run();

    if !timer_done.get() {
        if let Some(source_id) = timer_id.borrow_mut().take() {
            source_id.remove();
        }
    }

    if panel.remember_position {
        let width = window.width();
        let height = window.height();
        let mut store = state_store.borrow_mut();
        if use_layer {
            if width > 0 {
                store.panel.width = Some(width);
            }
            if height > 0 {
                store.panel.height = Some(height);
            }
            if !store.panel.user_positioned {
                store.panel.x = None;
                store.panel.y = None;
            }
        } else {
            apply_normal_window_size(&mut store, width, height);
        }
        let _ = save_state(&panel.state_path, &store);
    }
    let result = outcome.borrow_mut().take().unwrap_or(PanelOutcome::Closed);
    window.destroy();
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_command_spawns_detached_settings_subcommand() {
        let command = settings_command(Path::new("/usr/bin/snapread"));
        assert_eq!(command.get_program().to_string_lossy(), "/usr/bin/snapread");
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, vec!["settings".to_string()]);
    }
}
