use crate::form::{
    annotate_backend_options, capture_backend_options, copy_mode_options, load_form_from_path,
    ocr_engine_options, panel_backend_options, proxy_mode_options, save_form_to_path,
    target_lang_options, translate_engine_options, translate_llm_proxy_mode_options,
    DropdownOption, SettingsForm,
};
use gtk4 as gtk;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, CssProvider, DropDown, Entry, Frame, Grid, Label, Orientation,
    PolicyType, ScrolledWindow, Switch, Window,
};
use snapread_core::config::Config;
use snapread_core::i18n::{tr, Lang};
use snapread_core::{Result, SnapreadError};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Once;

static THEME_INIT: Once = Once::new();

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
        ".snapread-section-title { font-weight: bold; }\n\
         .snapread-error { padding: 4px 0; }\n\
         .snapread-status { padding: 2px 0; }\n",
    );
    if let Some(home) = std::env::var_os("HOME") {
        let path = PathBuf::from(home).join(".config/gtk-4.0/dank-colors.css");
        if let Ok(content) = std::fs::read_to_string(path) {
            css.push_str(&content);
        }
    }
    provider.load_from_string(&css);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_USER,
    );
}

fn localized_options(options: Vec<DropdownOption>, lang: Lang) -> Vec<DropdownOption> {
    options
        .into_iter()
        .map(|option| {
            if option.value.is_empty() {
                DropdownOption {
                    value: option.value,
                    label: tr(lang, "settings.proxy_inherit").to_string(),
                }
            } else {
                option
            }
        })
        .collect()
}

#[derive(Clone)]
struct BoundDropdown {
    dropdown: DropDown,
    values: Rc<Vec<String>>,
}

impl BoundDropdown {
    fn new(options: &[DropdownOption], current: &str) -> Self {
        let mut values: Vec<String> = options.iter().map(|o| o.value.clone()).collect();
        let mut labels: Vec<String> = options.iter().map(|o| o.label.clone()).collect();
        if !values.iter().any(|value| value == current) {
            values.insert(0, current.to_string());
            labels.insert(0, current.to_string());
        }
        let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let dropdown = DropDown::from_strings(&label_refs);
        dropdown.set_hexpand(true);
        let selected = values
            .iter()
            .position(|value| value == current)
            .unwrap_or(0) as u32;
        dropdown.set_selected(selected);
        Self {
            dropdown,
            values: Rc::new(values),
        }
    }

    fn set_value(&self, value: &str) {
        if let Some(index) = self.values.iter().position(|candidate| candidate == value) {
            self.dropdown.set_selected(index as u32);
        }
    }

    fn value(&self) -> String {
        self.values
            .get(self.dropdown.selected() as usize)
            .cloned()
            .unwrap_or_default()
    }

    fn widget(&self) -> &DropDown {
        &self.dropdown
    }
}

fn make_entry(text: &str, placeholder: &str) -> Entry {
    let entry = Entry::new();
    entry.set_text(text);
    entry.set_hexpand(true);
    if !placeholder.is_empty() {
        entry.set_placeholder_text(Some(placeholder));
    }
    entry
}

fn make_switch(active: bool) -> Switch {
    let switch = Switch::new();
    switch.set_active(active);
    switch.set_halign(gtk::Align::Start);
    switch
}

fn make_number_entry(text: &str) -> Entry {
    let entry = make_entry(text, "");
    entry.set_input_purpose(gtk::InputPurpose::Number);
    entry
}

#[derive(Clone)]
struct SettingsWidgets {
    ocr_engine: BoundDropdown,
    rapidocr_python: Entry,
    rapidocr_helper: Entry,
    ocr_lang: Entry,
    ocr_timeout_ms: Entry,
    ocr_llm_base_url: Entry,
    ocr_llm_endpoint: Entry,
    ocr_llm_model: Entry,
    ocr_llm_api_key_env: Entry,
    ocr_llm_proxy_mode: BoundDropdown,
    ocr_llm_proxy: Entry,
    translate_engine: BoundDropdown,
    target_lang: BoundDropdown,
    google_proxy_mode: BoundDropdown,
    google_proxy: Entry,
    translate_llm_base_url: Entry,
    translate_llm_endpoint: Entry,
    translate_llm_model: Entry,
    translate_llm_api_key_env: Entry,
    translate_llm_proxy_mode: BoundDropdown,
    translate_llm_proxy: Entry,
    capture_backend: BoundDropdown,
    annotate_backend: BoundDropdown,
    panel_backend: BoundDropdown,
    copy_mode: BoundDropdown,
    remember_position: Switch,
    notify_enabled: Switch,
    general_lang: Entry,
    error_label: Label,
    status_label: Label,
}

impl SettingsWidgets {
    fn new(form: &SettingsForm, lang: Lang) -> Self {
        let inherit_placeholder = tr(lang, "settings.inherit_placeholder");
        let error_label = Label::new(None);
        error_label.set_xalign(0.0);
        error_label.set_hexpand(true);
        error_label.set_wrap(true);
        error_label.set_css_classes(&["snapread-error"]);
        error_label.set_visible(false);
        let status_label = Label::new(None);
        status_label.set_xalign(0.0);
        status_label.set_hexpand(true);
        status_label.set_css_classes(&["snapread-status"]);
        status_label.set_visible(false);
        Self {
            ocr_engine: BoundDropdown::new(&ocr_engine_options(), &form.ocr_engine),
            rapidocr_python: make_entry(&form.rapidocr_python, ""),
            rapidocr_helper: make_entry(&form.rapidocr_helper, ""),
            ocr_lang: make_entry(&form.ocr_lang, ""),
            ocr_timeout_ms: make_number_entry(&form.ocr_timeout_ms),
            ocr_llm_base_url: make_entry(&form.ocr_llm_base_url, ""),
            ocr_llm_endpoint: make_entry(&form.ocr_llm_endpoint, ""),
            ocr_llm_model: make_entry(&form.ocr_llm_model, ""),
            ocr_llm_api_key_env: make_entry(&form.ocr_llm_api_key_env, ""),
            ocr_llm_proxy_mode: BoundDropdown::new(&proxy_mode_options(), &form.ocr_llm_proxy_mode),
            ocr_llm_proxy: make_entry(&form.ocr_llm_proxy, ""),
            translate_engine: BoundDropdown::new(
                &translate_engine_options(),
                &form.translate_engine,
            ),
            target_lang: BoundDropdown::new(&target_lang_options(), &form.target_lang),
            google_proxy_mode: BoundDropdown::new(&proxy_mode_options(), &form.google_proxy_mode),
            google_proxy: make_entry(&form.google_proxy, ""),
            translate_llm_base_url: make_entry(&form.translate_llm_base_url, inherit_placeholder),
            translate_llm_endpoint: make_entry(&form.translate_llm_endpoint, inherit_placeholder),
            translate_llm_model: make_entry(&form.translate_llm_model, inherit_placeholder),
            translate_llm_api_key_env: make_entry(
                &form.translate_llm_api_key_env,
                inherit_placeholder,
            ),
            translate_llm_proxy_mode: BoundDropdown::new(
                &localized_options(translate_llm_proxy_mode_options(), lang),
                &form.translate_llm_proxy_mode,
            ),
            translate_llm_proxy: make_entry(&form.translate_llm_proxy, inherit_placeholder),
            capture_backend: BoundDropdown::new(&capture_backend_options(), &form.capture_backend),
            annotate_backend: BoundDropdown::new(
                &annotate_backend_options(),
                &form.annotate_backend,
            ),
            panel_backend: BoundDropdown::new(&panel_backend_options(), &form.panel_backend),
            copy_mode: BoundDropdown::new(&copy_mode_options(), &form.copy_mode),
            remember_position: make_switch(form.remember_position),
            notify_enabled: make_switch(form.notify_enabled),
            general_lang: make_entry(&form.general_lang, ""),
            error_label,
            status_label,
        }
    }

    fn populate(&self, form: &SettingsForm) {
        self.ocr_engine.set_value(&form.ocr_engine);
        self.rapidocr_python.set_text(&form.rapidocr_python);
        self.rapidocr_helper.set_text(&form.rapidocr_helper);
        self.ocr_lang.set_text(&form.ocr_lang);
        self.ocr_timeout_ms.set_text(&form.ocr_timeout_ms);
        self.ocr_llm_base_url.set_text(&form.ocr_llm_base_url);
        self.ocr_llm_endpoint.set_text(&form.ocr_llm_endpoint);
        self.ocr_llm_model.set_text(&form.ocr_llm_model);
        self.ocr_llm_api_key_env.set_text(&form.ocr_llm_api_key_env);
        self.ocr_llm_proxy_mode.set_value(&form.ocr_llm_proxy_mode);
        self.ocr_llm_proxy.set_text(&form.ocr_llm_proxy);
        self.translate_engine.set_value(&form.translate_engine);
        self.target_lang.set_value(&form.target_lang);
        self.google_proxy_mode.set_value(&form.google_proxy_mode);
        self.google_proxy.set_text(&form.google_proxy);
        self.translate_llm_base_url
            .set_text(&form.translate_llm_base_url);
        self.translate_llm_endpoint
            .set_text(&form.translate_llm_endpoint);
        self.translate_llm_model.set_text(&form.translate_llm_model);
        self.translate_llm_api_key_env
            .set_text(&form.translate_llm_api_key_env);
        self.translate_llm_proxy_mode
            .set_value(&form.translate_llm_proxy_mode);
        self.translate_llm_proxy.set_text(&form.translate_llm_proxy);
        self.capture_backend.set_value(&form.capture_backend);
        self.annotate_backend.set_value(&form.annotate_backend);
        self.panel_backend.set_value(&form.panel_backend);
        self.copy_mode.set_value(&form.copy_mode);
        self.remember_position.set_active(form.remember_position);
        self.notify_enabled.set_active(form.notify_enabled);
        self.general_lang.set_text(&form.general_lang);
    }

    fn collect(&self, base: &SettingsForm) -> SettingsForm {
        let mut next = base.clone();
        next.ocr_engine = self.ocr_engine.value();
        next.rapidocr_python = self.rapidocr_python.text().to_string();
        next.rapidocr_helper = self.rapidocr_helper.text().to_string();
        next.ocr_lang = self.ocr_lang.text().to_string();
        next.ocr_timeout_ms = self.ocr_timeout_ms.text().to_string();
        next.ocr_llm_base_url = self.ocr_llm_base_url.text().to_string();
        next.ocr_llm_endpoint = self.ocr_llm_endpoint.text().to_string();
        next.ocr_llm_model = self.ocr_llm_model.text().to_string();
        next.ocr_llm_api_key_env = self.ocr_llm_api_key_env.text().to_string();
        next.ocr_llm_proxy_mode = self.ocr_llm_proxy_mode.value();
        next.ocr_llm_proxy = self.ocr_llm_proxy.text().to_string();
        next.translate_engine = self.translate_engine.value();
        next.target_lang = self.target_lang.value();
        next.google_proxy_mode = self.google_proxy_mode.value();
        next.google_proxy = self.google_proxy.text().to_string();
        next.translate_llm_base_url = self.translate_llm_base_url.text().to_string();
        next.translate_llm_endpoint = self.translate_llm_endpoint.text().to_string();
        next.translate_llm_model = self.translate_llm_model.text().to_string();
        next.translate_llm_api_key_env = self.translate_llm_api_key_env.text().to_string();
        next.translate_llm_proxy_mode = self.translate_llm_proxy_mode.value();
        next.translate_llm_proxy = self.translate_llm_proxy.text().to_string();
        next.capture_backend = self.capture_backend.value();
        next.annotate_backend = self.annotate_backend.value();
        next.panel_backend = self.panel_backend.value();
        next.copy_mode = self.copy_mode.value();
        next.remember_position = self.remember_position.is_active();
        next.notify_enabled = self.notify_enabled.is_active();
        next.general_lang = self.general_lang.text().to_string();
        next
    }
}

fn set_message(label: &Label, text: Option<&str>) {
    match text {
        Some(text) if !text.is_empty() => {
            label.set_text(text);
            label.set_visible(true);
        }
        _ => {
            label.set_text("");
            label.set_visible(false);
        }
    }
}

fn new_section(title: &str) -> (Frame, Grid) {
    let grid = Grid::new();
    grid.set_row_spacing(6);
    grid.set_column_spacing(10);
    grid.set_margin_top(8);
    grid.set_margin_bottom(8);
    grid.set_margin_start(8);
    grid.set_margin_end(8);
    let frame = Frame::new(Some(title));
    frame.set_child(Some(&grid));
    (frame, grid)
}

fn add_row(grid: &Grid, row: i32, label: &str, widget: &impl IsA<gtk::Widget>) {
    let label_widget = Label::new(Some(label));
    label_widget.set_xalign(0.0);
    grid.attach(&label_widget, 0, row, 1, 1);
    grid.attach(widget, 1, row, 1, 1);
}

fn build_root(
    widgets: &SettingsWidgets,
    lang: Lang,
    config_path: &Path,
) -> (GtkBox, Button, Button) {
    let root = GtkBox::new(Orientation::Vertical, 8);
    root.set_margin_start(12);
    root.set_margin_end(12);
    root.set_margin_top(12);
    root.set_margin_bottom(12);

    let content = GtkBox::new(Orientation::Vertical, 10);

    let (frame, grid) = new_section(tr(lang, "settings.section.ocr"));
    add_row(
        &grid,
        0,
        tr(lang, "settings.ocr.engine"),
        widgets.ocr_engine.widget(),
    );
    add_row(
        &grid,
        1,
        tr(lang, "settings.ocr.rapidocr_python"),
        &widgets.rapidocr_python,
    );
    add_row(
        &grid,
        2,
        tr(lang, "settings.ocr.rapidocr_helper"),
        &widgets.rapidocr_helper,
    );
    add_row(&grid, 3, tr(lang, "settings.ocr.lang"), &widgets.ocr_lang);
    add_row(
        &grid,
        4,
        tr(lang, "settings.ocr.timeout_ms"),
        &widgets.ocr_timeout_ms,
    );
    content.append(&frame);

    let (frame, grid) = new_section(tr(lang, "settings.section.ocr_llm"));
    add_row(
        &grid,
        0,
        tr(lang, "settings.llm.base_url"),
        &widgets.ocr_llm_base_url,
    );
    add_row(
        &grid,
        1,
        tr(lang, "settings.llm.endpoint"),
        &widgets.ocr_llm_endpoint,
    );
    add_row(
        &grid,
        2,
        tr(lang, "settings.llm.model"),
        &widgets.ocr_llm_model,
    );
    add_row(
        &grid,
        3,
        tr(lang, "settings.llm.api_key_env"),
        &widgets.ocr_llm_api_key_env,
    );
    add_row(
        &grid,
        4,
        tr(lang, "settings.llm.proxy_mode"),
        widgets.ocr_llm_proxy_mode.widget(),
    );
    add_row(
        &grid,
        5,
        tr(lang, "settings.llm.proxy"),
        &widgets.ocr_llm_proxy,
    );
    content.append(&frame);

    let (frame, grid) = new_section(tr(lang, "settings.section.translate"));
    add_row(
        &grid,
        0,
        tr(lang, "settings.translate.engine"),
        widgets.translate_engine.widget(),
    );
    add_row(
        &grid,
        1,
        tr(lang, "settings.translate.target_lang"),
        widgets.target_lang.widget(),
    );
    add_row(
        &grid,
        2,
        tr(lang, "settings.translate.google_proxy_mode"),
        widgets.google_proxy_mode.widget(),
    );
    add_row(
        &grid,
        3,
        tr(lang, "settings.translate.google_proxy"),
        &widgets.google_proxy,
    );
    let hint = Label::new(Some(tr(lang, "settings.translate.llm_override_hint")));
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    hint.set_css_classes(&["snapread-section-title"]);
    grid.attach(&hint, 0, 4, 2, 1);
    add_row(
        &grid,
        5,
        tr(lang, "settings.llm.base_url"),
        &widgets.translate_llm_base_url,
    );
    add_row(
        &grid,
        6,
        tr(lang, "settings.llm.endpoint"),
        &widgets.translate_llm_endpoint,
    );
    add_row(
        &grid,
        7,
        tr(lang, "settings.llm.model"),
        &widgets.translate_llm_model,
    );
    add_row(
        &grid,
        8,
        tr(lang, "settings.llm.api_key_env"),
        &widgets.translate_llm_api_key_env,
    );
    add_row(
        &grid,
        9,
        tr(lang, "settings.translate.llm_proxy_mode"),
        widgets.translate_llm_proxy_mode.widget(),
    );
    add_row(
        &grid,
        10,
        tr(lang, "settings.llm.proxy"),
        &widgets.translate_llm_proxy,
    );
    content.append(&frame);

    let (frame, grid) = new_section(tr(lang, "settings.section.capture"));
    add_row(
        &grid,
        0,
        tr(lang, "settings.capture.backend"),
        widgets.capture_backend.widget(),
    );
    add_row(
        &grid,
        1,
        tr(lang, "settings.annotate.backend"),
        widgets.annotate_backend.widget(),
    );
    content.append(&frame);

    let (frame, grid) = new_section(tr(lang, "settings.section.panel"));
    add_row(
        &grid,
        0,
        tr(lang, "settings.panel.backend"),
        widgets.panel_backend.widget(),
    );
    add_row(
        &grid,
        1,
        tr(lang, "settings.panel.copy_mode"),
        widgets.copy_mode.widget(),
    );
    add_row(
        &grid,
        2,
        tr(lang, "settings.panel.remember_position"),
        &widgets.remember_position,
    );
    add_row(
        &grid,
        3,
        tr(lang, "settings.notify.enabled"),
        &widgets.notify_enabled,
    );
    add_row(
        &grid,
        4,
        tr(lang, "settings.general.lang"),
        &widgets.general_lang,
    );
    content.append(&frame);

    let scrolled = ScrolledWindow::new();
    scrolled.set_policy(PolicyType::Never, PolicyType::Automatic);
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    scrolled.set_child(Some(&content));
    root.append(&scrolled);

    let bottom = GtkBox::new(Orientation::Vertical, 4);
    let path_label = Label::new(Some(&format!(
        "{}: {}",
        tr(lang, "settings.config_path"),
        config_path.display()
    )));
    path_label.set_xalign(0.0);
    path_label.set_hexpand(true);
    path_label.set_selectable(true);
    path_label.set_wrap(true);
    bottom.append(&path_label);
    bottom.append(&widgets.error_label);
    let buttons = GtkBox::new(Orientation::Horizontal, 8);
    buttons.append(&widgets.status_label);
    let reload_button = Button::with_label(tr(lang, "settings.reload"));
    let save_button = Button::with_label(tr(lang, "settings.save"));
    buttons.append(&reload_button);
    buttons.append(&save_button);
    bottom.append(&buttons);
    root.append(&bottom);

    (root, reload_button, save_button)
}

pub fn run_settings(config_path: &Path, lang: Lang) -> Result<()> {
    ensure_gtk()?;
    THEME_INIT.call_once(install_theme);
    let (initial_form, initial_error) = match load_form_from_path(config_path) {
        Ok(form) => (form, None),
        Err(err) => (
            SettingsForm::from_config(&Config::default()),
            Some(format!("{}: {err}", tr(lang, "settings.load_failed"))),
        ),
    };
    let widgets = SettingsWidgets::new(&initial_form, lang);
    let (root, reload_button, save_button) = build_root(&widgets, lang, config_path);
    if let Some(error) = initial_error {
        set_message(&widgets.error_label, Some(&error));
    }
    let base_form = Rc::new(RefCell::new(initial_form));
    {
        let widgets = widgets.clone();
        let base_form = base_form.clone();
        let config_path = config_path.to_path_buf();
        save_button.connect_clicked(move |_| {
            let form = widgets.collect(&base_form.borrow());
            match save_form_to_path(&config_path, &form) {
                Ok(()) => {
                    *base_form.borrow_mut() = form;
                    set_message(&widgets.status_label, Some(tr(lang, "settings.saved")));
                    set_message(&widgets.error_label, None);
                }
                Err(err) => {
                    set_message(
                        &widgets.error_label,
                        Some(&format!("{}: {err}", tr(lang, "settings.save_failed"))),
                    );
                    set_message(&widgets.status_label, None);
                }
            }
        });
    }
    {
        let widgets = widgets.clone();
        let base_form = base_form.clone();
        let config_path = config_path.to_path_buf();
        reload_button.connect_clicked(move |_| match load_form_from_path(&config_path) {
            Ok(form) => {
                widgets.populate(&form);
                *base_form.borrow_mut() = form;
                set_message(&widgets.status_label, Some(tr(lang, "settings.reloaded")));
                set_message(&widgets.error_label, None);
            }
            Err(err) => {
                set_message(
                    &widgets.error_label,
                    Some(&format!("{}: {err}", tr(lang, "settings.load_failed"))),
                );
                set_message(&widgets.status_label, None);
            }
        });
    }
    let window = Window::new();
    window.set_title(Some(tr(lang, "settings.title")));
    window.set_default_size(760, 680);
    window.set_resizable(true);
    window.set_child(Some(&root));
    let main_loop = glib::MainLoop::new(None, false);
    {
        let main_loop = main_loop.clone();
        window.connect_close_request(move |_| {
            main_loop.quit();
            glib::Propagation::Stop
        });
    }
    window.present();
    main_loop.run();
    window.destroy();
    Ok(())
}
