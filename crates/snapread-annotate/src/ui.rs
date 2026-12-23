use crate::action::{write_action_file, OverlayAction};
use crate::geometry::{place_toolbar, Point, Rect, SelectionModel, ViewTransform, TOOLBAR_GAP};
use crate::lock::OverlayLock;
use crate::render::{
    composite_region, load_png_transfer, paint_background, paint_shapes_view, save_png,
};
use crate::shape::{
    shape_is_valid, update_active_shape, AnnotationState, Color, Shape, Tool, LINE_WIDTHS,
};
use crate::util::{timing_log, timing_log_elapsed};
use cairo::ImageSurfaceDataOwned;
use gtk4 as gtk;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, CssProvider, DrawingArea, Entry, EventControllerKey,
    EventControllerMotion, GestureClick, Orientation, Overlay, PropagationPhase, Window,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use snapread_core::{Result, SnapreadError};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    Select,
    Shape,
}

struct TextEdit {
    image_pos: Point,
}

struct TextInput {
    window: Window,
    entry: Entry,
}

struct OverlayState {
    image: Option<cairo::ImageSurface>,
    image_size: (f64, f64),
    selection: SelectionModel,
    annotations: AnnotationState,
    tool: Tool,
    color: Color,
    line_width: f64,
    drag_mode: DragMode,
    shape_start: Option<Point>,
    active_shape: Option<Shape>,
    text_edit: Option<TextEdit>,
    view: ViewTransform,
    started: Instant,
    dark_frame_logged: bool,
    image_frame_logged: bool,
}

impl OverlayState {
    fn new(started: Instant) -> Self {
        Self {
            image: None,
            image_size: (0.0, 0.0),
            selection: SelectionModel::new(0.0, 0.0),
            view: ViewTransform::fit(1.0, 1.0, 1.0, 1.0),
            annotations: AnnotationState::default(),
            tool: Tool::Pen,
            color: Color::PRESETS[0],
            line_width: LINE_WIDTHS[1],
            drag_mode: DragMode::None,
            shape_start: None,
            active_shape: None,
            text_edit: None,
            started,
            dark_frame_logged: false,
            image_frame_logged: false,
        }
    }

    fn set_image(&mut self, image: cairo::ImageSurface) {
        let image_size = (image.width() as f64, image.height() as f64);
        self.image = Some(image);
        self.image_size = image_size;
        self.selection = SelectionModel::new(image_size.0, image_size.1);
        self.view = ViewTransform::fit(image_size.0, image_size.1, image_size.0, image_size.1);
    }
}

fn current_view(state: &OverlayState, drawing_area: &DrawingArea) -> ViewTransform {
    let width = drawing_area.width().max(1) as f64;
    let height = drawing_area.height().max(1) as f64;
    ViewTransform::fit(width, height, state.image_size.0, state.image_size.1)
}

fn tool_label(tool: Tool, zh: bool) -> &'static str {
    match tool {
        Tool::Pen => {
            if zh {
                "画笔"
            } else {
                "Pen"
            }
        }
        Tool::Highlighter => {
            if zh {
                "荧光笔"
            } else {
                "Highlighter"
            }
        }
        Tool::Arrow => {
            if zh {
                "箭头"
            } else {
                "Arrow"
            }
        }
        Tool::Rect => {
            if zh {
                "矩形"
            } else {
                "Rect"
            }
        }
        Tool::Text => {
            if zh {
                "文字"
            } else {
                "Text"
            }
        }
    }
}

fn width_label(index: usize, zh: bool) -> &'static str {
    match index {
        0 => {
            if zh {
                "细"
            } else {
                "S"
            }
        }
        1 => {
            if zh {
                "中"
            } else {
                "M"
            }
        }
        _ => {
            if zh {
                "粗"
            } else {
                "L"
            }
        }
    }
}

fn key_matches_letter(keyval: gdk::Key, letter: char) -> bool {
    keyval
        .to_unicode()
        .map(|ch| ch.eq_ignore_ascii_case(&letter))
        .unwrap_or(false)
}

fn localized(zh: bool, zh_text: &'static str, en_text: &'static str) -> &'static str {
    if zh {
        zh_text
    } else {
        en_text
    }
}

fn set_selected(button: &Button, selected: bool) {
    if selected {
        button.add_css_class("snapread-selected");
    } else {
        button.remove_css_class("snapread-selected");
    }
}

fn refresh_classes(
    tool_buttons: &[(Tool, Button)],
    color_buttons: &[(usize, Button)],
    width_buttons: &[(usize, Button)],
    state: &OverlayState,
) {
    for (tool, button) in tool_buttons {
        set_selected(button, *tool == state.tool);
    }
    for (index, button) in color_buttons {
        set_selected(button, Color::PRESETS[*index] == state.color);
    }
    for (index, button) in width_buttons {
        set_selected(
            button,
            (LINE_WIDTHS[*index] - state.line_width).abs() < f64::EPSILON,
        );
    }
}

fn update_toolbar(toolbar: &GtkBox, state: &Rc<RefCell<OverlayState>>, drawing_area: &DrawingArea) {
    let (selection, image_size, width, height) = {
        let st = state.borrow();
        let selection = st
            .selection
            .committed()
            .filter(|_| !st.selection.is_dragging());
        (
            selection,
            st.image_size,
            drawing_area.width() as f64,
            drawing_area.height() as f64,
        )
    };
    let Some(selection) = selection else {
        toolbar.set_visible(false);
        return;
    };
    if width <= 0.0 || height <= 0.0 {
        toolbar.set_visible(false);
        return;
    }
    let (min_w, nat_w, _, _) = toolbar.measure(Orientation::Horizontal, -1);
    let (min_h, nat_h, _, _) = toolbar.measure(Orientation::Vertical, -1);
    let toolbar_width = if nat_w > 1 {
        nat_w.max(min_w) as f64
    } else {
        600.0
    };
    let toolbar_height = if nat_h > 1 {
        nat_h.max(min_h) as f64
    } else {
        40.0
    };
    let view = ViewTransform::fit(width, height, image_size.0, image_size.1);
    let selection_view = view.image_rect_to_view(selection);
    let pos = place_toolbar(
        selection_view,
        (toolbar_width, toolbar_height),
        (width, height),
        TOOLBAR_GAP,
    );
    toolbar.set_margin_start(pos.x.round().max(0.0) as i32);
    toolbar.set_margin_top(pos.y.round().max(0.0) as i32);
    toolbar.set_visible(true);
}

fn install_css() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let provider = CssProvider::new();
    provider.load_from_string(
        ".snapread-annotate-toolbar { background-color: rgba(24, 24, 24, 0.92); border-radius: 10px; padding: 6px; }\n\
         .snapread-annotate-toolbar button { min-height: 26px; min-width: 26px; padding: 2px 8px; }\n\
         .snapread-selected { border: 2px solid #ffffff; }\n\
         .snapread-color { background-image: none; min-width: 22px; min-height: 22px; padding: 0; border: 2px solid transparent; }\n\
         .snapread-color-0 { background-color: #ff3b30; }\n\
         .snapread-color-1 { background-color: #ffcc00; }\n\
         .snapread-color-2 { background-color: #34c759; }\n\
         .snapread-color-3 { background-color: #0a84ff; }\n\
         .snapread-color-4 { background-color: #ffffff; }\n\
         .snapread-color.snapread-selected { border-color: #ffffff; }\n",
    );
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

fn acquire_default_lock() -> Result<Option<OverlayLock>> {
    let started = Instant::now();
    let lock = OverlayLock::acquire_default()?;
    timing_log("overlay.lock", started.elapsed());
    Ok(lock)
}

fn spawn_image_loader<F>(loader: F) -> mpsc::Receiver<Result<ImageSurfaceDataOwned>>
where
    F: FnOnce() -> Result<PathBuf> + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let worker_started = Instant::now();
        let capture_started = Instant::now();
        let path_result = loader();
        timing_log("worker.capture", capture_started.elapsed());
        let result = match path_result {
            Ok(path) => {
                let decode_started = Instant::now();
                let decoded = load_png_transfer(&path);
                timing_log("worker.decode", decode_started.elapsed());
                decoded
            }
            Err(err) => Err(err),
        };
        timing_log("worker.total", worker_started.elapsed());
        let _ = tx.send(result);
    });
    rx
}

pub fn run_overlay(
    input_png: impl AsRef<Path>,
    output_png: impl AsRef<Path>,
    action_file: impl AsRef<Path>,
    lang: &str,
) -> Result<OverlayAction> {
    let input_png = input_png.as_ref().to_path_buf();
    let Some(lock) = acquire_default_lock()? else {
        return Ok(OverlayAction::Canceled);
    };
    run_overlay_with_loader_locked(move || Ok(input_png), output_png, action_file, lang, lock)
}

pub fn run_overlay_with_loader<F>(
    loader: F,
    output_png: impl AsRef<Path>,
    action_file: impl AsRef<Path>,
    lang: &str,
) -> Result<OverlayAction>
where
    F: FnOnce() -> Result<PathBuf> + Send + 'static,
{
    let Some(lock) = acquire_default_lock()? else {
        return Ok(OverlayAction::Canceled);
    };
    run_overlay_with_loader_locked(loader, output_png, action_file, lang, lock)
}

pub fn run_overlay_with_loader_locked<F>(
    loader: F,
    output_png: impl AsRef<Path>,
    action_file: impl AsRef<Path>,
    lang: &str,
    lock: OverlayLock,
) -> Result<OverlayAction>
where
    F: FnOnce() -> Result<PathBuf> + Send + 'static,
{
    let started = Instant::now();
    let output_png = output_png.as_ref().to_path_buf();
    let action_file = action_file.as_ref().to_path_buf();
    let rx = spawn_image_loader(loader);
    run_overlay_inner(rx, output_png, action_file, lang, lock, started)
}

fn run_overlay_inner(
    rx: mpsc::Receiver<Result<ImageSurfaceDataOwned>>,
    output_png: PathBuf,
    action_file: PathBuf,
    lang: &str,
    _lock: OverlayLock,
    started: Instant,
) -> Result<OverlayAction> {
    let init_started = Instant::now();
    if !gtk::is_initialized() {
        gtk::init().map_err(|err| SnapreadError::Unavailable(format!("GTK 初始化失败: {err}")))?;
    }
    timing_log("overlay.gtk_init", init_started.elapsed());
    let css_started = Instant::now();
    install_css();
    timing_log("overlay.css", css_started.elapsed());
    let window_started = Instant::now();
    let zh = lang.trim().to_ascii_lowercase().starts_with("zh");

    let window = Window::new();
    window.set_title(Some("snapread-annotate"));
    window.set_decorated(false);
    window.set_default_size(1280, 720);
    let mut layer_window = false;
    if gtk4_layer_shell::is_supported() {
        window.init_layer_shell();
        if window.is_layer_window() {
            layer_window = true;
            // 默认放在 Top, 让 fcitx5 候选窗 (Overlay) 始终盖在覆盖层之上。
            window.set_layer(Layer::Top);
            window.set_keyboard_mode(KeyboardMode::Exclusive);
            window.set_namespace(Some("snapread-annotate"));
            for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
                window.set_anchor(edge, true);
            }
            window.set_exclusive_zone(0);
        } else {
            window.fullscreen();
        }
    } else {
        window.fullscreen();
    }

    let tool_buttons: Vec<(Tool, Button)> = Tool::ALL
        .iter()
        .map(|tool| (*tool, Button::with_label(tool_label(*tool, zh))))
        .collect();
    let color_buttons: Vec<(usize, Button)> = (0..Color::PRESETS.len())
        .map(|index| {
            let button = Button::new();
            button.add_css_class("snapread-color");
            button.add_css_class(&format!("snapread-color-{index}"));
            button.set_size_request(24, 24);
            (index, button)
        })
        .collect();
    let width_buttons: Vec<(usize, Button)> = (0..LINE_WIDTHS.len())
        .map(|index| (index, Button::with_label(width_label(index, zh))))
        .collect();
    let undo_button = Button::with_label(localized(zh, "撤销", "Undo"));
    let ocr_button = Button::with_label("OCR");
    let translate_button = Button::with_label(localized(zh, "翻译", "Translate"));
    let cancel_button = Button::with_label(localized(zh, "取消", "Cancel"));

    let toolbar = GtkBox::new(Orientation::Horizontal, 4);
    toolbar.add_css_class("snapread-annotate-toolbar");
    toolbar.set_halign(Align::Start);
    toolbar.set_valign(Align::Start);
    toolbar.set_visible(false);
    for (_, button) in &tool_buttons {
        toolbar.append(button);
    }
    for (_, button) in &color_buttons {
        toolbar.append(button);
    }
    for (_, button) in &width_buttons {
        toolbar.append(button);
    }
    toolbar.append(&undo_button);
    toolbar.append(&ocr_button);
    toolbar.append(&translate_button);
    toolbar.append(&cancel_button);

    let drawing_area = DrawingArea::new();
    drawing_area.set_hexpand(true);
    drawing_area.set_vexpand(true);
    drawing_area.set_focusable(true);

    let overlay = Overlay::new();
    overlay.set_child(Some(&drawing_area));
    overlay.add_overlay(&toolbar);

    let state = Rc::new(RefCell::new(OverlayState::new(started)));
    let text_input: Rc<RefCell<Option<TextInput>>> = Rc::new(RefCell::new(None));
    let outcome: Rc<RefCell<Option<OverlayAction>>> = Rc::new(RefCell::new(None));
    let error_slot: Rc<RefCell<Option<SnapreadError>>> = Rc::new(RefCell::new(None));
    let main_loop = glib::MainLoop::new(None, false);

    {
        let state = state.clone();
        drawing_area.set_draw_func(move |_, cr, width, height| {
            let mut st = state.borrow_mut();
            if st.image.is_some() {
                let view = ViewTransform::fit(
                    width as f64,
                    height as f64,
                    st.image_size.0,
                    st.image_size.1,
                );
                st.view = view;
                let view_size = (width as f64, height as f64);
                let selection = st.selection.active_rect();
                if let Some(image) = st.image.as_ref() {
                    let _ = paint_background(cr, image, &view, view_size, selection);
                }
                let shapes: &[Shape] = if st.drag_mode == DragMode::Select {
                    &[]
                } else {
                    st.annotations.shapes()
                };
                let _ = paint_shapes_view(cr, &view, selection, shapes);
                if let Some(active) = &st.active_shape {
                    let _ = paint_shapes_view(cr, &view, selection, std::slice::from_ref(active));
                }
                if let Some(selection) = selection {
                    let rect = view.image_rect_to_view(selection);
                    if cr.save().is_ok() {
                        cr.set_source_rgba(0.35, 0.65, 1.0, 1.0);
                        cr.set_line_width(2.0);
                        cr.rectangle(rect.x, rect.y, rect.width, rect.height);
                        let _ = cr.stroke();
                        let _ = cr.restore();
                    }
                }
                if !st.image_frame_logged {
                    st.image_frame_logged = true;
                    timing_log_elapsed("overlay.first_image_frame", st.started);
                }
            } else {
                if cr.save().is_ok() {
                    cr.set_source_rgba(0.05, 0.05, 0.05, 1.0);
                    cr.rectangle(0.0, 0.0, width as f64, height as f64);
                    let _ = cr.fill();
                    let _ = cr.restore();
                }
                if !st.dark_frame_logged {
                    st.dark_frame_logged = true;
                    timing_log_elapsed("overlay.first_dark_frame", st.started);
                }
            }
        });
    }

    let confirm: Rc<dyn Fn(OverlayAction)> = {
        let state = state.clone();
        let outcome = outcome.clone();
        let error_slot = error_slot.clone();
        let main_loop = main_loop.clone();
        let output_png = output_png.clone();
        let action_file = action_file.clone();
        Rc::new(move |action| {
            let output_result = {
                let st = state.borrow();
                let Some(selection) = st.selection.committed() else {
                    return;
                };
                let bounds = Rect::new(0.0, 0.0, st.image_size.0, st.image_size.1);
                let Some(region) = selection.to_pixel_rect(bounds) else {
                    *error_slot.borrow_mut() =
                        Some(SnapreadError::Backend("选区为空或超出图片范围".into()));
                    main_loop.quit();
                    return;
                };
                let Some(image) = st.image.as_ref() else {
                    return;
                };
                composite_region(image, region, st.annotations.shapes())
            };
            let result = output_result.and_then(|output| {
                save_png(&output, &output_png)?;
                write_action_file(&action_file, action)?;
                Ok(())
            });
            match result {
                Ok(()) => {
                    *outcome.borrow_mut() = Some(action);
                    main_loop.quit();
                }
                Err(err) => {
                    *error_slot.borrow_mut() = Some(err);
                    main_loop.quit();
                }
            }
        })
    };

    let cancel: Rc<dyn Fn()> = {
        let outcome = outcome.clone();
        let main_loop = main_loop.clone();
        Rc::new(move || {
            let mut slot = outcome.borrow_mut();
            if slot.is_none() {
                *slot = Some(OverlayAction::Canceled);
            }
            drop(slot);
            main_loop.quit();
        })
    };

    let commit_text: Rc<dyn Fn()> = {
        let state = state.clone();
        let text_input = text_input.clone();
        let drawing_area = drawing_area.clone();
        let window = window.clone();
        Rc::new(move || {
            let Some(input) = text_input.borrow_mut().take() else {
                return;
            };
            let text = input.entry.text().to_string();
            input.window.set_visible(false);
            input.window.destroy();
            if layer_window {
                window.set_layer(Layer::Top);
                window.set_keyboard_mode(KeyboardMode::Exclusive);
            }
            let edit = state.borrow_mut().text_edit.take();
            drawing_area.grab_focus();
            window.present();
            if let Some(edit) = edit {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    let mut st = state.borrow_mut();
                    let shape =
                        Shape::text(edit.image_pos, trimmed.to_string(), st.color, st.line_width);
                    st.annotations.add(shape);
                }
                drawing_area.queue_draw();
            }
        })
    };

    let open_text_edit: Rc<dyn Fn(Point)> = {
        let state = state.clone();
        let text_input = text_input.clone();
        let commit_text = commit_text.clone();
        let confirm = confirm.clone();
        let overlay_window = window.clone();
        Rc::new(move |image_pos| {
            if text_input.borrow().is_some() {
                commit_text();
            }
            let input_window = Window::new();
            input_window.set_title(Some("snapread-text-input"));
            input_window.set_decorated(false);
            input_window.set_resizable(false);
            input_window.set_default_size(320, -1);
            let entry = Entry::new();
            entry.set_size_request(300, -1);
            entry.set_margin_start(10);
            entry.set_margin_end(10);
            entry.set_margin_top(8);
            entry.set_margin_bottom(8);
            entry.set_placeholder_text(Some(localized(
                zh,
                "输入文字，Enter 提交",
                "Type text, Enter to commit",
            )));
            input_window.set_child(Some(&entry));
            // 普通 xdg toplevel 的 GtkEntry 在 Hyprland 下 IME 正常; 编辑期间把
            // 覆盖层降到 Bottom 并释放键盘, 避免它盖住输入窗或抢占焦点。
            if layer_window {
                overlay_window.set_layer(Layer::Bottom);
                overlay_window.set_keyboard_mode(KeyboardMode::None);
            }
            state.borrow_mut().text_edit = Some(TextEdit { image_pos });
            let key_controller = EventControllerKey::new();
            key_controller.set_propagation_phase(PropagationPhase::Capture);
            {
                let commit_text = commit_text.clone();
                let confirm = confirm.clone();
                key_controller.connect_key_pressed(move |_, keyval, _, modifiers| {
                    let ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
                    if keyval == gdk::Key::Escape
                        || keyval == gdk::Key::Return
                        || keyval == gdk::Key::KP_Enter
                    {
                        commit_text();
                        return glib::Propagation::Stop;
                    }
                    if ctrl && key_matches_letter(keyval, 'e') {
                        commit_text();
                        confirm(OverlayAction::OcrAndTranslate);
                        return glib::Propagation::Stop;
                    }
                    if ctrl && key_matches_letter(keyval, 'o') {
                        commit_text();
                        confirm(OverlayAction::OcrOnly);
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                });
            }
            input_window.add_controller(key_controller);
            {
                let commit_text = commit_text.clone();
                input_window.connect_close_request(move |_| {
                    commit_text();
                    glib::Propagation::Stop
                });
            }
            {
                let commit_text = commit_text.clone();
                entry.connect_activate(move |_| commit_text());
            }
            *text_input.borrow_mut() = Some(TextInput {
                window: input_window.clone(),
                entry: entry.clone(),
            });
            input_window.present();
            GtkWindowExt::set_focus(&input_window, Some(&entry));
            entry.grab_focus();
        })
    };

    for (tool, button) in &tool_buttons {
        let state = state.clone();
        let drawing_area = drawing_area.clone();
        let tool_buttons = tool_buttons.clone();
        let color_buttons = color_buttons.clone();
        let width_buttons = width_buttons.clone();
        let tool = *tool;
        button.connect_clicked(move |_| {
            {
                let mut st = state.borrow_mut();
                st.tool = tool;
                refresh_classes(&tool_buttons, &color_buttons, &width_buttons, &st);
            }
            drawing_area.queue_draw();
        });
    }
    for (index, button) in &color_buttons {
        let state = state.clone();
        let drawing_area = drawing_area.clone();
        let tool_buttons = tool_buttons.clone();
        let color_buttons = color_buttons.clone();
        let width_buttons = width_buttons.clone();
        let index = *index;
        button.connect_clicked(move |_| {
            {
                let mut st = state.borrow_mut();
                st.color = Color::PRESETS[index];
                refresh_classes(&tool_buttons, &color_buttons, &width_buttons, &st);
            }
            drawing_area.queue_draw();
        });
    }
    for (index, button) in &width_buttons {
        let state = state.clone();
        let drawing_area = drawing_area.clone();
        let tool_buttons = tool_buttons.clone();
        let color_buttons = color_buttons.clone();
        let width_buttons = width_buttons.clone();
        let index = *index;
        button.connect_clicked(move |_| {
            {
                let mut st = state.borrow_mut();
                st.line_width = LINE_WIDTHS[index];
                refresh_classes(&tool_buttons, &color_buttons, &width_buttons, &st);
            }
            drawing_area.queue_draw();
        });
    }
    {
        let state = state.clone();
        let drawing_area = drawing_area.clone();
        undo_button.connect_clicked(move |_| {
            state.borrow_mut().annotations.undo();
            drawing_area.queue_draw();
        });
    }
    {
        let commit_text = commit_text.clone();
        let confirm = confirm.clone();
        ocr_button.connect_clicked(move |_| {
            commit_text();
            confirm(OverlayAction::OcrOnly);
        });
    }
    {
        let commit_text = commit_text.clone();
        let confirm = confirm.clone();
        translate_button.connect_clicked(move |_| {
            commit_text();
            confirm(OverlayAction::OcrAndTranslate);
        });
    }
    {
        let cancel = cancel.clone();
        cancel_button.connect_clicked(move |_| cancel());
    }
    {
        let st = state.borrow();
        refresh_classes(&tool_buttons, &color_buttons, &width_buttons, &st);
    }

    let key_controller = EventControllerKey::new();
    key_controller.set_propagation_phase(PropagationPhase::Capture);
    {
        let state = state.clone();
        let drawing_area = drawing_area.clone();
        let confirm = confirm.clone();
        let cancel = cancel.clone();
        let commit_text = commit_text.clone();
        key_controller.connect_key_pressed(move |_, keyval, _, modifiers| {
            let ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
            let editing = state.borrow().text_edit.is_some();
            if editing {
                if keyval == gdk::Key::Escape
                    || keyval == gdk::Key::Return
                    || keyval == gdk::Key::KP_Enter
                {
                    commit_text();
                    return glib::Propagation::Stop;
                }
                if ctrl && key_matches_letter(keyval, 'e') {
                    commit_text();
                    confirm(OverlayAction::OcrAndTranslate);
                    return glib::Propagation::Stop;
                }
                return glib::Propagation::Proceed;
            }
            if keyval == gdk::Key::Escape {
                cancel();
                return glib::Propagation::Stop;
            }
            if (ctrl && key_matches_letter(keyval, 'e'))
                || keyval == gdk::Key::Return
                || keyval == gdk::Key::KP_Enter
            {
                confirm(OverlayAction::OcrAndTranslate);
                return glib::Propagation::Stop;
            }
            if ctrl && key_matches_letter(keyval, 'o') {
                confirm(OverlayAction::OcrOnly);
                return glib::Propagation::Stop;
            }
            if ctrl && key_matches_letter(keyval, 'z') {
                state.borrow_mut().annotations.undo();
                drawing_area.queue_draw();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(key_controller);

    let click = GestureClick::new();
    click.set_button(1);
    {
        let state = state.clone();
        let drawing_area = drawing_area.clone();
        let commit_text = commit_text.clone();
        let open_text_edit = open_text_edit.clone();
        click.connect_pressed(move |_, _n_press, x, y| {
            if state.borrow().image.is_none() {
                return;
            }
            if state.borrow().text_edit.is_some() {
                commit_text();
            }
            let (has_selection, inside, tool, image_point) = {
                let st = state.borrow();
                let view = current_view(&st, &drawing_area);
                let image_point = view.view_to_image(Point::new(x, y));
                let committed = st.selection.committed();
                let inside = committed
                    .map(|rect| rect.contains(image_point))
                    .unwrap_or(false);
                (committed.is_some(), inside, st.tool, image_point)
            };
            if !has_selection || !inside {
                let mut st = state.borrow_mut();
                st.drag_mode = DragMode::Select;
                st.active_shape = None;
                st.shape_start = None;
                st.selection.begin_drag(image_point);
                drawing_area.queue_draw();
                return;
            }
            match tool {
                Tool::Text => open_text_edit(image_point),
                Tool::Pen | Tool::Highlighter | Tool::Arrow | Tool::Rect => {
                    let mut st = state.borrow_mut();
                    let color = st.color;
                    let line_width = st.line_width;
                    let shape = match tool {
                        Tool::Pen => Shape::pen(vec![image_point], color, line_width),
                        Tool::Highlighter => {
                            Shape::highlighter(vec![image_point], color, line_width)
                        }
                        Tool::Arrow => Shape::arrow(image_point, image_point, color, line_width),
                        Tool::Rect => Shape::rect(
                            Rect::from_points(image_point, image_point),
                            color,
                            line_width,
                        ),
                        Tool::Text => unreachable!("文字工具已在前面处理"),
                    };
                    st.active_shape = Some(shape);
                    st.shape_start = Some(image_point);
                    st.drag_mode = DragMode::Shape;
                    drawing_area.queue_draw();
                }
            }
        });
    }
    let motion = EventControllerMotion::new();
    {
        let state = state.clone();
        let drawing_area = drawing_area.clone();
        motion.connect_motion(move |_, x, y| {
            let mut st = state.borrow_mut();
            if st.image.is_none() || st.drag_mode == DragMode::None {
                return;
            }
            let view = current_view(&st, &drawing_area);
            let image_point = view.view_to_image(Point::new(x, y));
            match st.drag_mode {
                DragMode::Select => st.selection.update_drag(image_point),
                DragMode::Shape => {
                    let start = st.shape_start;
                    if let Some(shape) = st.active_shape.as_mut() {
                        update_active_shape(shape, start, image_point);
                    }
                }
                DragMode::None => {}
            }
            drawing_area.queue_draw();
        });
    }
    {
        let state = state.clone();
        let drawing_area = drawing_area.clone();
        let toolbar = toolbar.clone();
        click.connect_released(move |_, _n_press, x, y| {
            let (mode, image_point) = {
                let st = state.borrow();
                let view = current_view(&st, &drawing_area);
                (st.drag_mode, view.view_to_image(Point::new(x, y)))
            };
            match mode {
                DragMode::Select => {
                    {
                        let mut st = state.borrow_mut();
                        st.selection.update_drag(image_point);
                        if st.selection.finish_drag() {
                            st.annotations.clear();
                            st.active_shape = None;
                        }
                        st.drag_mode = DragMode::None;
                    }
                    update_toolbar(&toolbar, &state, &drawing_area);
                    drawing_area.queue_draw();
                }
                DragMode::Shape => {
                    {
                        let mut st = state.borrow_mut();
                        let start = st.shape_start;
                        if let Some(shape) = st.active_shape.as_mut() {
                            update_active_shape(shape, start, image_point);
                        }
                        let shape = st.active_shape.take();
                        st.shape_start = None;
                        st.drag_mode = DragMode::None;
                        if let Some(shape) = shape {
                            if shape_is_valid(&shape) {
                                st.annotations.add(shape);
                            }
                        }
                    }
                    drawing_area.queue_draw();
                }
                DragMode::None => {}
            }
        });
    }
    drawing_area.add_controller(click);
    drawing_area.add_controller(motion);

    {
        let state = state.clone();
        let toolbar = toolbar.clone();
        drawing_area.connect_resize(move |area, _, _| {
            update_toolbar(&toolbar, &state, area);
        });
    }
    {
        let cancel = cancel.clone();
        window.connect_close_request(move |_| {
            cancel();
            glib::Propagation::Stop
        });
    }
    timing_log_elapsed("overlay.window_build", window_started);

    let apply_image: Rc<dyn Fn(ImageSurfaceDataOwned)> = {
        let state = state.clone();
        let drawing_area = drawing_area.clone();
        let window = window.clone();
        Rc::new(move |data| {
            let surface = data.into_inner();
            let width = surface.width();
            let height = surface.height();
            {
                let mut st = state.borrow_mut();
                st.set_image(surface);
            }
            window.set_default_size(width.max(1), height.max(1));
            drawing_area.queue_draw();
            timing_log_elapsed("overlay.image_applied", started);
        })
    };

    let mut already_loaded = false;
    match rx.try_recv() {
        Ok(Ok(data)) => {
            apply_image(data);
            already_loaded = true;
        }
        Ok(Err(err)) => {
            return Err(err);
        }
        Err(TryRecvError::Disconnected) => {
            return Err(SnapreadError::Backend("截图线程意外退出".into()));
        }
        Err(TryRecvError::Empty) => {}
    }

    let timer_id: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    if !already_loaded {
        let apply_image = apply_image.clone();
        let error_slot = error_slot.clone();
        let main_loop = main_loop.clone();
        let timer_id_inner = timer_id.clone();
        let source_id =
            glib::timeout_add_local(Duration::from_millis(5), move || match rx.try_recv() {
                Ok(Ok(data)) => {
                    apply_image(data);
                    *timer_id_inner.borrow_mut() = None;
                    glib::ControlFlow::Break
                }
                Ok(Err(err)) => {
                    *error_slot.borrow_mut() = Some(err);
                    *timer_id_inner.borrow_mut() = None;
                    main_loop.quit();
                    glib::ControlFlow::Break
                }
                Err(TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(TryRecvError::Disconnected) => {
                    *error_slot.borrow_mut() =
                        Some(SnapreadError::Backend("截图线程意外退出".into()));
                    *timer_id_inner.borrow_mut() = None;
                    main_loop.quit();
                    glib::ControlFlow::Break
                }
            });
        *timer_id.borrow_mut() = Some(source_id);
    }

    window.set_child(Some(&overlay));
    let present_started = Instant::now();
    window.present();
    timing_log("overlay.present", present_started.elapsed());
    drawing_area.grab_focus();
    {
        let state = state.clone();
        let toolbar = toolbar.clone();
        let drawing_area = drawing_area.clone();
        glib::idle_add_local_once(move || {
            update_toolbar(&toolbar, &state, &drawing_area);
        });
    }
    main_loop.run();
    if let Some(source_id) = timer_id.borrow_mut().take() {
        source_id.remove();
    }
    if let Some(input) = text_input.borrow_mut().take() {
        input.window.destroy();
    }
    window.destroy();

    if let Some(err) = error_slot.borrow_mut().take() {
        return Err(err);
    }
    let action = outcome
        .borrow_mut()
        .take()
        .unwrap_or(OverlayAction::Canceled);
    Ok(action)
}
