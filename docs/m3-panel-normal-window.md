# M3 结果面板普通窗口改造记录

## 决策（A 方案）

结果面板默认改为普通 xdg-shell 顶层窗口（`GtkWindow`），拖动、浮动、焦点和位置全部交给合成器处理；
放弃结果面板“默认居中 + 记住上次位置”的行为（Wayland 客户端拿不到自身窗口全局坐标，对 Hyprland 不合适）。
全屏截图遮罩（`snapread-annotate`）仍使用 layer-shell，不在本次改动范围内。

Hyprland 侧通过用户已有的 `~/.config/hypr/custom.lua` 中 `class=^(snapread)$`、`float=true` 规则让面板浮起，
无需在 snapread 代码中处理浮动。

面板在 Wayland 下的 app_id 固定为 `snapread`：`ensure_gtk` 在创建窗口前调用
`glib::set_prgname(Some("snapread"))`，GTK4 Wayland 在未设置 `GtkApplication` 时用 GLib prgname 作为
`xdg_toplevel.set_app_id` 的值（`GtkApplication` 的 application_id 必须是带点的合法 D-Bus 名，无法直接写成
`snapread`，因此不使用 `GtkApplication`）。

## 后端选择（`backend.rs`）

- `panel.backend = "auto"`（默认）：有 `WAYLAND_DISPLAY` 或 `DISPLAY` 时选择 `gtk_window`，不再在 wlroots 上自动选
  `gtk_layer`；无图形显示时返回 `none`。
- `panel.backend = "gtk_window"` / `"gtk-window"`：显式普通窗口；无显示时报不可用。
- `panel.backend = "gtk_layer"` / `"gtk-layer"`：显式保留 layer-shell 路径；在 Wayland 且非 GNOME 且运行时
  `gtk4_layer_shell::is_supported()` 为真时使用 `gtk_layer`，否则有显示时降级为 `gtk_window`，无显示时报不可用。
  运行时 `init_layer_shell` 失败也会降级普通窗口。
- `panel.backend = "none"`：不显示面板。

## 普通窗口路径（`ui.rs`）

- `build_window` 保持 `decorated=false` + `resizable=true`，自带标题栏；标题栏用 `GtkWindowHandle` 包装，
  拖动由 GTK 调用合成器 `xdg_toplevel.move` 完成，按钮点击和窗口关闭/缩放仍由 GTK/合成器正常处理。
- 普通窗口路径不调用任何 layer-shell API（`gtk4_layer_shell::is_supported()` 也只在显式 `gtk_layer` 时调用），
  不设置 margin，不做居中计算，不读取/写入 `x`/`y`/`user_positioned`。
- `state.json` 在普通窗口路径只持久化 `width`/`height`；`x`/`y`/`user_positioned` 字段保留用于兼容读取
  （显式 `gtk_layer` 路径仍使用位置记忆），普通窗口保存时通过 `apply_normal_window_size` 清除这些位置字段，
  避免残留位置影响后续显式 layer-shell 路径。标记为兼容字段，普通窗口不再写入或使用。

## layer-shell 可选路径（显式 `gtk-layer`）

- 拖动不再使用 `GtkGestureDrag` 的相对 offset 直接设置 margin：旧实现中窗口随拖动移动后，控件内相对 offset
  被窗口位移抵消，形成反馈环（约 0.5x，HiDPI 下更明显）。
- 新逻辑在 `drag-begin` 记录起始 margin 和起始绝对指针位置；`drag-update` 用当前事件在窗口内的坐标加上窗口
  当前 margin 得到显示器坐标下的绝对指针位置 `ptr`，再按
  `new_margin = drag_start_margin + (ptr - ptr_start)` 计算并夹回显示器范围，做到 1:1。
- margin 单位核实：`gtk4-layer-shell` 的 `set_margin` 将数值原样传给
  `zwlr_layer_surface_v1.set_margin`，没有乘 scale；GTK 的窗口尺寸、显示器几何和事件坐标同为逻辑像素，
  Hyprland 的 layer-shell 布局也按逻辑像素处理。因此去掉旧实现中按 `scale_factor` 乘/除的换算。
  纯函数 `position_to_margin` / `margin_to_position` / `max_margin` / `pointer_on_monitor` /
  `drag_new_margin` 均只做逻辑像素运算。
- 位置记忆仍仅在显式 `gtk_layer` 路径生效；普通窗口不使用保存的位置。

## 测试覆盖

- `crates/snapread-panel/src/backend.rs`：`auto` 在 wlroots Wayland 上选择 `gtk_window`；显式 `gtk_layer` 仍选择
  `gtk_layer`；GNOME/X11/无 layer-shell 降级与无显示处理。
- `crates/snapread-panel/src/state.rs`：普通窗口状态保存只写 `width`/`height`，清除 `x`/`y`/`user_positioned`，
  保留未知字段；旧 state 的位置字段仍可兼容读取。
- `crates/snapread-panel/src/logic.rs`：位置与 margin 按逻辑像素互转（含副屏偏移）、最大 margin、
  绝对指针 1:1 拖动与边界夹取、窗口移动后同一指针再次计算保持稳定（无反馈环）。

## 未验证 / 待人工验证

本环境按约定未运行交互式 GUI，以下需要在真实 Hyprland 会话中人工确认：

- Hyprland 下 `snapread` 面板的 `app_id`/class 确实匹配 `^(snapread)$` 并自动浮起。
- 普通窗口标题栏拖动是否 1:1 跟手、关闭按钮可点、窗口可缩放/关闭。
- 显式 `panel.backend = "gtk-layer"` 下拖动在 scale=1 与 HiDPI 下是否严格 1:1，以及拖动结束保存的位置下次
  启动能否恢复。
- 旧 `state.json` 中残留 `x`/`y`/`user_positioned` 时普通窗口是否完全忽略并在关闭后清除。

## 本轮检查

- `cargo fmt --check`：通过。
- `cargo clippy --all-targets -- -D warnings`：通过。
- `cargo test`：160 个单元测试全部通过（snapread-adapters 69，snapread-annotate 17，
  snapread-cli 6，snapread-core 49，snapread-panel 19），doctest 0 个通过/0 个失败。
