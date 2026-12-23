# M3 结果面板位置与拖动修复记录

> 后续更新（普通窗口方案 A）见 `docs/m3-panel-normal-window.md`：默认后端已改为普通窗口，
> 普通窗口不再居中/记忆位置；layer-shell 拖动改为绝对指针 1:1 且 margin 单位确认为 GTK 逻辑像素，
> 本文中关于默认后端、普通窗口位置记忆和 margin 物理像素的结论已被取代。

## 背景

用户实测发现 `snapread-panel` 存在两个问题：

1. 面板弹出时没有居中：旧 `state.json` 里的 `x`/`y` 会被无条件当作初始位置使用。
2. 标题栏拖动不跟手：HiDPI 下向上拖动 100px，面板只移动约 50px。

## 实现

### 位置状态（`state.rs`）

- `PanelState` 新增 `user_positioned: bool`，读取时缺省为 `false`，序列化时仅在 `true` 时写出该字段。
- 旧 `state.json` 没有 `user_positioned` 字段，解析为 `false`；即使文件里留有旧的 `x`/`y` 也会被忽略，不再影响初始位置。
- 只有用户真正拖动标题栏并产生位移后，才在 `drag_end` 中写入 `x`/`y` 与 `user_positioned=true`。
- 关闭面板时只保存 `width`/`height`；未定位过时清掉旧 `x`/`y`，已定位过时保留拖动写入的位置。
- 新保存的 `x`/`y` 是显示器全局应用像素坐标（GTK 逻辑像素），与窗口尺寸、GDK 显示器几何同一坐标系。

### 位置纯逻辑（`logic.rs`）

- `MonitorGeometry`、`PanelSize`、`Position` 与纯函数：
  - `centered_position`：按面板尺寸和显示器几何计算居中位置。
  - `clamp_position`：把面板位置夹回显示器可见区域，面板大于显示器时贴显示器原点。
  - `resolve_initial_position`：未保存位置或保存位置不在当前显示器内时居中；保存位置在显示器内但面板越界时夹回可见区域。
  - `position_to_margin` / `margin_to_position`：在应用像素坐标与 layer-shell margin 坐标之间按 scale 换算。
  - `max_margin`：按显示器、面板尺寸与 scale 计算 margin 允许的最大值。
  - `drag_new_margin`：把 GTK 拖拽 offset（应用像素）乘以 scale 换算到 margin 单位，并夹回 `[0, max_margin]`。

### GTK 面板（`ui.rs`）

- 启动时通过指针所在 surface 查焦点显示器，失败时回退到显示器列表首项（主显示器）；显式用 `gtk_layer_set_monitor` 把 layer surface 放到该显示器。
- 初始位置只接受 `user_positioned=true` 且 `x`/`y` 齐全的保存值，否则在焦点显示器居中；保存值越界时按 `resolve_initial_position` 处理。
- layer-shell margin 按 surface 物理像素生效，而 GTK 的显示器几何、窗口尺寸和 `GestureDrag` offset 是应用像素：
  - 初始居中位置与保存位置通过 `position_to_margin` 乘 `monitor.scale_factor()` 转成 margin。
  - 拖动更新使用 `window.scale_factor()` 调用 `drag_new_margin`，再设置 Left/Top margin。
  - 拖动结束时把 margin 换回全局应用像素，夹回当前显示器后保存，并同步最终 margin。
- 普通浮动窗（`gtk_window`）在 Wayland 下无法主动设置窗口坐标，仍由合成器放置；不写 `x`/`y`，位置记忆按 `docs/plan.md` 降级为居中。

## 测试与验证

- `cargo fmt --check`：通过。
- `cargo clippy --all-targets -- -D warnings`：通过。
- `cargo test`：151 个单元测试全部通过（snapread-adapters 69，snapread-annotate 12，
  snapread-core 49，snapread-cli 3，snapread-panel 18），无 doctest 失败。
  沙箱默认 `TMPDIR` 只读会导致 rustdoc doctest 创建临时目录失败，本次使用
  `TMPDIR=$PWD/target/tmp` 执行。

新增测试覆盖：

- `state.rs`：旧 state 无 `user_positioned` 视为未定位；`user_positioned=true` 往返保存；未定位状态不写出该字段。
- `logic.rs`：主/副显示器居中几何；无保存值居中；保存位置在显示器内越界时夹回；保存位置在显示器外或为负时居中；scale=1/2 下位置与 margin 互转及最大值；拖动换算在 scale=1 与 scale=2 下的 1:1 行为与边界夹取。

## 未验证 / 待人工验证

本环境遵循约定未运行交互式 GUI 程序，以下内容需要在真实图形会话中人工确认：

- Hyprland/wlroots 下弹出面板是否默认在鼠标所在显示器居中，旧 `state.json` 是否不再导致偏移。
- 拖动标题栏在 scale=1 与 scale=2（以及实际 HiDPI 缩放）下是否严格 1:1 跟手；当前实现基于实测现象假设 `gtk4-layer-shell` margin 按 surface 物理像素生效。
- 拖动后写入的 `state.json` 是否包含 `user_positioned: true` 与新的 `x`/`y`，下次启动是否恢复到同一位置。
- 面板拖到屏幕边缘或面板尺寸大于显示器时的夹取表现；拔掉副屏、修改分辨率/缩放后保存位置是否回到居中或可见区域。
- 多显示器混合缩放、拖动过程中 scale factor 变化、以及焦点显示器切换的边界情况。
- 普通浮动窗（GNOME/X11）的居中与拖动表现；当前未主动设置窗口位置。
- 未在真实 GUI 中验证 `gtk_layer_set_monitor` 与 margin 组合在多显示器下的实际落点。
