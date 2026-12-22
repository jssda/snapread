use crate::backend::{resolve_backend, PanelEnv, ResolvedPanelBackend};
use crate::clipboard;
use crate::logic::{copy_payload, CopyTarget};
use crate::state::{load_state, save_state, StateFile};
use gtk4 as gtk;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, CssProvider, DropDown, EventControllerKey, GestureDrag, Label,
    Orientation, PolicyType, ScrolledWindow, Spinner, TextView, Window, WindowHandle,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use snapread_core::config::{env_state_path, PanelBackend, PanelConfig};
use snapread_core::i18n::{tr, Lang};
use snapread_core::model::{LangOption, PanelModel, PanelOutcome, RerunRequest};
use snapread_core::traits::Panel;
use snapread_core::{Result, SnapreadError};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Once;

static THEME_INIT: Once = Once::new();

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
        run_panel(self, model)
    }
}

fn ensure_gtk() -> Result<()> {
    if gtk::is_initialized() {
        return Ok(());
    }
    gtk::init().map_err(|err| SnapreadError::Unavailable(format!("GTK 初始化失败: {err}")))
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

fn configure_layer_shell(window: &Window, x: i32, y: i32) {
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    window.set_namespace(Some("snapread-panel"));
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Left, true);
    window.set_anchor(Edge::Right, false);
    window.set_anchor(Edge::Bottom, false);
    window.set_margin(Edge::Left, x);
    window.set_margin(Edge::Top, y);
    window.set_exclusive_zone(0);
}

fn monitor_geometry() -> Option<(i32, i32, i32, i32)> {
    let display = gdk::Display::default()?;
    let monitors = display.monitors();
    let monitor = monitors.item(0)?.downcast::<gdk::Monitor>().ok()?;
    let geometry = monitor.geometry();
    Some((
        geometry.x(),
        geometry.y(),
        geometry.width(),
        geometry.height(),
    ))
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

fn run_panel(panel: &GtkPanel, model: &PanelModel) -> Result<PanelOutcome> {
    ensure_gtk()?;
    let mut env = PanelEnv::detect();
    env.layer_shell_supported = if env.wayland_display && !env.gnome {
        gtk4_layer_shell::is_supported()
    } else {
        false
    };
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
    let (saved_x, saved_y, saved_width, saved_height) = {
        let store = state_store.borrow();
        (
            store.panel.x,
            store.panel.y,
            store.panel.width,
            store.panel.height,
        )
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

    let (initial_x, initial_y) = if use_layer {
        match (saved_x, saved_y) {
            (Some(x), Some(y)) => (x.max(0), y.max(0)),
            _ => {
                if let Some((mx, my, mw, mh)) = monitor_geometry() {
                    (
                        (mx + (mw - default_width).max(0) / 2).max(0),
                        (my + (mh - default_height).max(0) / 2).max(0),
                    )
                } else {
                    (100, 100)
                }
            }
        }
    } else {
        (saved_x.unwrap_or(0), saved_y.unwrap_or(0))
    };
    if use_layer {
        configure_layer_shell(&window, initial_x, initial_y);
    }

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

    let current_pos = Rc::new(Cell::new((initial_x, initial_y)));
    if use_layer {
        let drag = GestureDrag::new();
        let drag_start = Rc::new(Cell::new((initial_x, initial_y)));
        {
            let drag_start = drag_start.clone();
            let current_pos = current_pos.clone();
            drag.connect_drag_begin(move |_, _, _| {
                drag_start.set(current_pos.get());
            });
        }
        {
            let drag_start = drag_start.clone();
            let current_pos = current_pos.clone();
            let window = window.clone();
            drag.connect_drag_update(move |_, offset_x, offset_y| {
                let (start_x, start_y) = drag_start.get();
                let x = (start_x + offset_x.round() as i32).max(0);
                let y = (start_y + offset_y.round() as i32).max(0);
                window.set_margin(Edge::Left, x);
                window.set_margin(Edge::Top, y);
                current_pos.set((x, y));
            });
        }
        {
            let current_pos = current_pos.clone();
            let state_store = state_store.clone();
            let state_path = panel.state_path.clone();
            let remember_position = panel.remember_position;
            drag.connect_drag_end(move |_, _, _| {
                if !remember_position {
                    return;
                }
                let (x, y) = current_pos.get();
                let mut store = state_store.borrow_mut();
                store.panel.x = Some(x);
                store.panel.y = Some(y);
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
    controls.append(&Label::new(Some(tr(panel.lang, "panel.ocr_engine"))));
    controls.append(&ocr_dropdown);
    controls.append(&Label::new(Some(tr(panel.lang, "panel.translate_engine"))));
    controls.append(&translate_dropdown);
    controls.append(&Label::new(Some(tr(panel.lang, "panel.target_lang"))));
    controls.append(&lang_dropdown);
    controls.append(&rerun_button);
    root.append(&controls);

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
    if let Some(error) = &model.error {
        spinner.set_visible(false);
        bar_label.set_text(&format!("{}: {error}", tr(panel.lang, "panel.error")));
        retry_button.set_visible(true);
    } else if model.original.is_empty() && model.translation.is_none() {
        spinner.start();
        bar_label.set_text(tr(panel.lang, "panel.loading"));
        retry_button.set_visible(false);
    } else {
        bar.set_visible(false);
    }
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

    let connect_copy = |button: &Button, target: CopyTarget| {
        let model = model.clone();
        let outcome = outcome.clone();
        let main_loop = main_loop.clone();
        let status_label = status_label.clone();
        let lang = panel.lang;
        button.connect_clicked(move |_| {
            let text = copy_payload(&model, target);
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

    window.set_child(Some(&root));
    window.present();
    main_loop.run();

    if panel.remember_position {
        let width = window.width();
        let height = window.height();
        let mut store = state_store.borrow_mut();
        if width > 0 {
            store.panel.width = Some(width);
        }
        if height > 0 {
            store.panel.height = Some(height);
        }
        if use_layer {
            let (x, y) = current_pos.get();
            store.panel.x = Some(x);
            store.panel.y = Some(y);
        }
        let _ = save_state(&panel.state_path, &store);
    }
    let result = outcome.borrow_mut().take().unwrap_or(PanelOutcome::Closed);
    window.destroy();
    Ok(result)
}
