# M2 验证记录

验证日期：2026-12-22。工作树：`hermes-dsh/m2-panel-7dd4`（分支 `hermes-dsh/m2-panel-7dd4`）。

> 历史说明: 本记录验证时默认 RapidOCR 解释器仍指向借用的 `~/.local/share/gradia-capture/venv/bin/python`; 当前默认值已改为 snapread 自己的 `~/.local/share/snapread/venv/bin/python`, 由 `scripts/install.sh` 自动创建, 下文出现的 gradia-capture 路径仅反映当时环境。

## 依赖与版本

- 系统库：`pkg-config --modversion gtk4` = 4.18.6；`pkg-config --modversion gtk4-layer-shell-0` = 1.0.4。
- Rust crate：`gtk4` 0.11.5（启用 `v4_18` feature）、`gtk4-layer-shell` 0.8.1、`gtk4-layer-shell-sys` 0.6.1、
  `gdk4` 0.11.5、`glib` 0.22.11。
- 剪贴板方案：优先 `wl-copy`，失败退 `xclip -selection clipboard`，再退 `xsel --clipboard --input`；
  三者都是系统外部命令，未引入 arboard 等额外 Rust 依赖。单次写入超时 2 秒。

## 构建与测试

沙箱环境 `TMPDIR` 与 `~/.cargo` 默认只读，以下命令在命令前设置
`CARGO_HOME=$PWD/target/cargo-home`、`TMPDIR=$PWD/target/tmp` 后执行。

- `cargo fmt --check`：通过。
- `cargo clippy --all-targets -- -D warnings`：通过。
- `cargo test`：93 个测试全部通过（snapread-core 39，snapread-adapters 42，
  snapread-panel 10，snapread-cli 2）。未在测试中初始化 GTK 或打开窗口。
- `cargo build --release`：成功（`target/release/snapread`）。

新增测试覆盖：

- `snapread-core`：PanelModel 字段、PanelOutcome / RerunRequest、12 种目标语言 code+label、
  `panel.backend` 的 `gtk_layer`/`gtk-layer`/`gtk_window`/`gtk-window`/`none` 解析、
  `run_ocr_translate`（已有图片重跑、翻译失败保留原文、LLM 一体化调用）。
- `snapread-panel`：`state.json` 读写/缺失/残缺/损坏回退及未知字段保留、
  后端解析矩阵（wlroots Wayland layer / GNOME 降级 window / X11 window / 无显示 none / 显式 none）、
  copy_mode 剪贴板内容选择、剪贴板命令优先级。
- `snapread-cli`：流水线输出到 PanelModel 的转换、RerunRequest 选择更新与非法目标语言拒绝。

## `snapread doctor`

默认环境（DSH shell 未设置 `WAYLAND_DISPLAY` 与 `DISPLAY`）：

```
snapread doctor (zh_CN)
XDG_CURRENT_DESKTOP: Hyprland
HYPRLAND_INSTANCE_SIGNATURE: <unset>
配置文件: /home/jssd/.config/snapread/config.toml (不存在（使用默认值）)
capture 后端: dms
annotate 后端: host
ocr 后端: rapidocr_py
translate 后端: google (configured=inherit)
panel 后端: none (configured=auto)
依赖检查:
  dms: 存在 (/usr/bin/dms)
  grim: 缺失
  slurp: 缺失
  rapidocr python: /home/jssd/.local/share/gradia-capture/venv/bin/python (存在)
  ocr_helper: /home/jssd/.local/share/snapread/ocr_helper.py (缺失)
  annotate external command: 缺失
```

补充验证（仅设置环境变量或临时配置，不初始化 GTK）：

- `WAYLAND_DISPLAY=wayland-1`、`XDG_CURRENT_DESKTOP=Hyprland`、`panel.backend=auto`：
  `panel 后端: gtk_layer (configured=auto)`。
- `WAYLAND_DISPLAY=wayland-1`、`XDG_CURRENT_DESKTOP=GNOME`、`panel.backend=auto`：
  `panel 后端: gtk_window (configured=auto)`。
- `DISPLAY=:0`、无 `WAYLAND_DISPLAY`、`XDG_CURRENT_DESKTOP=KDE`、`panel.backend=auto`：
  `panel 后端: gtk_window (configured=auto)`。
- 无显示环境显式 `panel.backend="gtk_window"`：
  `panel 后端: 不可用 (不可用: 没有可用的图形显示（WAYLAND_DISPLAY/DISPLAY 均未设置）) (configured=gtk_window)`。
- `panel.backend="none"`：`panel 后端: none (configured=none)`。

## `--no-panel` 与 M1 输出

使用工作树内临时配置（`ocr.rapidocr_helper` 指向仓库 `python/ocr_helper.py`），
显式补充 `WAYLAND_DISPLAY=wayland-1` 与 `HYPRLAND_INSTANCE_SIGNATURE=<hypr 目录名>` 后执行：

```bash
snapread capture full --no-panel --out-dir <工作树>/target/m2-verify/out
```

- 退出码 0；未弹出 GTK 面板，未创建 `state.json`。
- stdout 与 M1 一致：先输出 `截图已保存: <png>`，随后输出 `原文:` 与 `译文:` 两段文本；
  capture-dms -> OCR（rapidocr）-> translate（google）均成功。
- `snapread capture full --json --out-dir <工作树>/target/m2-verify/out` 同样不弹面板，
  退出码 0，输出包含 `capture`、`ocr`、`translation`、`translation_error`、`total_ms` 的 JSON。

## 实现要点

- 面板 crate `snapread-panel`：`GtkPanel` 实现 `core::Panel::show`，阻塞运行 GTK 主循环，
  关闭/复制按钮/重新识别按钮返回 `PanelOutcome`。
- 自动后端：`WAYLAND_DISPLAY` 非空、非 GNOME 且运行时 `gtk4_layer_shell::is_supported()` 为真时使用
  layer-shell（overlay 层、`KeyboardMode::Exclusive`、Top/Left 锚点 + margin 定位与拖动）；
  否则使用普通 `Window`（`WindowHandle` 拖动）。运行时 layer 初始化失败也会降级普通窗口。
- 状态：`env_state_path()`（`XDG_STATE_HOME` 或 `~/.local/state/snapread/state.json`），
  读写时用 `#[serde(default)]` 与 `flatten` 保留未知字段，兼容已有字段。
- 普通窗口在 Wayland 下无法读取窗口坐标：保存尺寸，位置保留已存值，属于尽力而为。
- `copy_mode`：`text` 固定复制原文；`translation` 固定复制译文（无译文时退原文）；
  `both` 时复制原文按钮取原文、复制译文按钮取译文（无译文时退原文）。
  复制按钮返回 `CopiedOriginal` / `CopiedTranslation`；`Ctrl+C` 复制当前选中文本且不关闭面板。
- 重新识别：面板返回 `Rerun(RerunRequest)` 后，CLI 用已保存的抓图调用 `run_ocr_translate`
  重跑 OCR+翻译并再次 `show`，直到 `Closed` / 复制返回；翻译失败保留 OCR 原文并在错误条显示原因。
  错误条“重试”按钮使用当前下拉选择重新识别。

## 未验证 / 待人工验证

- 真实图形会话下的 layer-shell 面板显示（Hyprland/wlroots）：overlay 层、键盘焦点、Esc 关闭、
  Ctrl+C 复制选中文本、标题栏拖动更新 margin 并写入 `state.json`、跨次启动位置恢复。
- GNOME/X11 普通浮动窗的显示、`WindowHandle` 拖动、尺寸保存与位置尽力而为。
- 真实剪贴板粘贴结果（`wl-copy` / `xclip` / `xsel` 与系统选择/剪贴板交互）；目前仅验证命令选择逻辑。
- 下拉框切换引擎/目标语言后点击“重新识别”的完整交互、加载指示与错误条重试的视觉效果。
- DMS 主题 `~/.config/gtk-4.0/dank-colors.css` 存在时的实际渲染效果。
- `dms screenshot region` / `draw` 交互抓图未运行；LLM OCR/翻译仅用本地 mock HTTP server 测试。
