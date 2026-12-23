# M4 自研标注覆盖层实现记录

后续修复 (单实例锁、启动并行化与计时、IME 输入小窗、面板模式错误日志) 见
`docs/m4-overlay-fixes.md`; 本文保留 M4 初始实现记录。

## 背景

`snapread capture region` 默认走 DMS 宿主标注时, 进入的是 DMS 内置 QML draw 覆盖层,
无法提供 OCR/翻译按钮, 也无法绑定 `Ctrl+E` 等快捷键。本轮新增自研 GTK4 覆盖层
`snapread-annotate`, 并在 `annotate.backend=builtin` 或默认 `auto` 顺序下使用,
选区完成后即可直接选择仅 OCR 或 OCR+翻译。

## 新增 crate: `snapread-annotate`

目录 `crates/snapread-annotate`, 已加入 workspace, 依赖 `snapread-core`、`gtk4`、
`gtk4-layer-shell` 与 `cairo-rs` (启用 `png` feature)。

库入口:

```rust
pub fn run_overlay(
    input_png: impl AsRef<Path>,
    output_png: impl AsRef<Path>,
    action_file: impl AsRef<Path>,
    lang: &str,
) -> Result<OverlayAction>
```

`OverlayAction`:

- `OcrOnly`: 动作文件内容 `ocr`, 只做 OCR, 跳过翻译。
- `OcrAndTranslate`: 动作文件内容 `both`, 做 OCR 与翻译。
- `Canceled`: 不写输出图与动作文件, CLI 映射为退出码 2。

模块划分:

- `geometry.rs`: `Point`/`Rect`/`PixelRect`、`ViewTransform` (图片与全屏窗口坐标的
  fit/letterbox 映射)、`SelectionModel` (拖拽选区、最小尺寸阈值、重新拖拽替换)、
  工具栏避让选区的定位算法。
- `shape.rs`: 工具 `pen`/`highlighter`/`arrow`/`rect`/`text`, 5 种颜色预设
  (红/黄/绿/蓝/白), 3 档线宽 (2/4/8), 形状包围盒与命中测试, 撤销栈
  `AnnotationState`。
- `render.rs`: 纯 Cairo 渲染, 负责 PNG 解码/编码、按选区原像素裁剪、
  将形状合成到裁剪后的 `ImageSurface`; 不依赖 GTK 或显示。
- `action.rs`: 动作枚举与动作文件读写。
- `ui.rs`: GTK4 覆盖层窗口与交互。

## 覆盖层交互

- 窗口: GTK4 + `gtk4-layer-shell`, `Layer::Overlay`, 四边 anchor 全屏,
  `KeyboardMode::Exclusive`, namespace `snapread-annotate`; 运行环境不支持
  layer-shell 时降级为普通全屏窗口。
- 背景: 冻结的整屏截图按比例铺满并压暗, 选区内部恢复原亮度; 选区边框高亮。
- 选区: 鼠标左键拖拽画选区, `Esc` 取消覆盖层; 选区外重新拖拽会替换选区
  (替换后清空旧标注); 选区内部拖拽按当前工具绘制标注。
- 工具栏: 选区出现后显示, 根据选区位置优先放在选区下方, 下方放不下则放上方,
  避免遮挡选区; 工具栏包含:
  - 标注工具按钮: 画笔、荧光笔 (半透明)、箭头、矩形、文字、撤销。
  - 5 个颜色预设按钮与 3 个线宽按钮, 当前选中项有高亮边框。
  - 操作按钮: `OCR`、`翻译`、`取消`。
- 文字: 选择文字工具后在选区内点击出现 `GtkEntry`, 使用标准 GTK 输入法上下文
  (支持 fcitx5); `Enter` 或 `Esc` 提交当前文字并退出编辑, 再次 `Esc` 才取消覆盖层。
- 快捷键: `Ctrl+E` 或 `Enter` = OCR+翻译; `Ctrl+O` = 仅 OCR; `Ctrl+Z` = 撤销;
  `Esc` = 取消 (文字编辑中先退出编辑)。文字编辑中 `Ctrl+E` 会先提交文字再确认。
- 确认: 按选区整数像素范围裁剪原图, 用 Cairo 以原分辨率合成标注形状并写 PNG;
  随后写动作文件 (`ocr` 或 `both`) 并返回对应 `OverlayAction`。取消不写任何文件。

## CLI/core 接入

- 配置默认 `annotate.order` 改为 `["builtin", "host", "external"]`; `annotate.backend`
  为 `auto` 时 `builtin` 视为可用, 显式 `host`/`external` 仍按原路径工作。
- `snapread capture` 在 `region`/`draw` 且解析结果为 `builtin` 时:
  1. 用当前 capture 后端非交互抓整屏 (`mode=Full`, `annotate=false`) 到输出目录下的
     临时子目录。
  2. 调用 `run_overlay` 得到裁剪/标注后的 PNG 与 action。
  3. 清理临时子目录; 若取消则返回 `Canceled` (退出码 2), 不进入 OCR。
  4. 继续原有 OCR/翻译/结果面板流程, 复用 loading 面板。
- `action=OcrOnly` 时:
  - 非面板/`--json` 路径调用 `run_ocr_translate` 时不传翻译引擎, 输出译文为空,
    JSON 中 `translation`/`translation_error` 仍保留字段且为 `null`。
  - 面板路径启动 `PanelJob::ocr_only`, 新增 `PanelUpdate::OcrOnlyReady` 让加载态
    直接进入 `Idle`; `PanelModel.translation` 保持空。
  - 面板 fallback 同样跳过翻译。
- 非 `region`/`draw` 模式不会触发 builtin 覆盖层, 保持原有非交互抓图行为。
- `snapread annotate <in> <out>` 的 builtin 分支直接对输入图运行 `run_overlay`,
  取消时退出码 2。
- `snapread-adapters` 中旧的 `BuiltinAnnotate` 占位 (返回 Unavailable) 已移除,
  builtin 实现统一在 `snapread-annotate`。

## 测试与验证

- `cargo fmt --check`: 通过。
- `cargo clippy --all-targets -- -D warnings`: 通过。
- `cargo test`: 143 个单元测试全部通过, 无 doctest:
  - `snapread-core`: 49 (新增默认 annotate 顺序与 builtin 解析、OCR-only 面板状态)
  - `snapread-adapters`: 69
  - `snapread-annotate`: 12 (几何/选区/工具栏定位、形状命中与撤销、Cairo 导出尺寸与
    像素/半透明荧光笔、动作文件与是否翻译决策)
  - `snapread-panel`: 10
  - `snapread-cli`: 3 (新增 action 是否翻译决策与 OCR-only 失败路径)
- 测试均不初始化 GTK 或打开窗口; 沙箱中 `TMPDIR` 只读, 运行测试时设置
  `TMPDIR=$PWD/target/tmp`。
- `cargo build --release`: 成功。

## 未验证 / 待人工验证

本环境遵循约定未运行交互式 GUI, 以下需要在真实 Hyprland/DMS 图形会话中人工确认:

- layer-shell overlay 层是否覆盖全屏、独占键盘焦点、背景截图压暗与选区高亮效果。
- 鼠标拖拽选区、`Esc` 取消、选区外重新拖拽替换选区、选区内部绘制标注的实际手感。
- 工具栏是否随选区正确出现在上方/下方且不遮挡选区, 以及按钮选中态样式。
- 画笔/荧光笔/箭头/矩形/文字绘制, 文字输入与 fcitx5 中文输入、`Enter`/`Esc` 行为。
- `Ctrl+E`/`Enter` 一键 OCR+翻译、`Ctrl+O` 仅 OCR、`Ctrl+Z` 撤销、`Esc` 取消。
- 取消时不写输出图和动作文件且 `snapread capture region` 退出码为 2。
- 真实截图/多显示器/HiDPI 下导出 PNG 尺寸是否为选区原像素尺寸、标注是否对齐。
- `snapread capture region` 默认进入自研覆盖层, OCR-only 时 loading 面板结束后译文为空,
  OCR+翻译时进入现有翻译与结果面板流程。
- 显式 `annotate.backend=host` 与 `annotate.backend=external` 路径回归。
- `snapread annotate <in> <out>` 在真实图形会话中的 builtin 交互与取消退出码。
- 无 layer-shell 环境 (GNOME/X11) 降级普通全屏窗口的显示效果 (非主要目标平台)。
