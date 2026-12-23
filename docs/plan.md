# snapread 方案

Rust 跨平台截图 → 标注 → OCR → 翻译 → 结果面板工具。替代 GNOME 下 `~/project/gradia-capture` 的效果，
在 Hyprland + DMS 上首先落地，架构上支持 GNOME/KDE/macOS/Windows 适配。

## 决策记录

- 项目名：`snapread`（不另起中文名）。二进制 `snapread`。
- OCR 输入：**标注了就用标注后的图，没标注就用原图**（即流水线当前图，`ocr.on_annotated` 概念取消，
  直接对标注阶段输出做 OCR）。
- 键位：**只改 `Print`**（`Ctrl+Print` / `Alt+Print` 保持 DMS 默认）。
- 与 DMS 集成度尽量低：不写 DMS 插件、不 import DMS/QML/Quickshell、不改 DMS 本体；
  DMS 只作为外部命令 `dms screenshot` 使用，失败降级 grim/slurp。
- 标注能力链有显式开关 `annotate.backend = auto|host|external|builtin|none`，不满意宿主可直接写死
  `builtin`（M4 自研）或 `external`（satty 等）。

## 目标与非目标

目标：截图 →（可选标注）→ OCR → 翻译 → 并排结果面板；中文界面；行为对齐 gradia-capture fork。
非目标：录屏、图片管理、云端上传、第一版自研抓屏协议。

## 架构

```
键位（custom.lua: Print）
  └─ snapread capture region
       ├─ config.toml + state.json
       ├─ capture adapter  → PNG 路径
       ├─ annotate adapter → PNG 路径（host/external/builtin/none）
       ├─ ocr adapter      → OcrResult
       ├─ translate adapter→ Translation
       ├─ panel adapter    → 结果面板（gtk-layer / gtk-window / none）
       └─ notify adapter
```

## 仓库布局

```
~/project/snapread/
  Cargo.toml                    # workspace
  crates/
    snapread-core/              # 无平台依赖：pipeline、trait、config、i18n、错误
    snapread-cli/               # bin: snapread
    snapread-annotate/          # bin: snapread-annotate（M4 自研标注器）
    snapread-adapters/
      capture/{dms,grim,portal,gnome,macos,win,x11}/
      ocr/{rapidocr_py,llm,vision_macos,winrt}/
      translate/{google,llm}/
      panel/{gtk_layer,gtk_window}/
      notify/{freedesktop,macos,win}/
  python/ocr_helper.py          # 从 gradia-capture 拷贝，独立 CLI，JSON 契约不变
  docs/plan.md
  scripts/selftest.sh
```

## CLI

| 命令 | 用途 |
|---|---|
| `snapread capture [region\|window\|full\|draw\|last]` | 完整流水线（默认 region） |
| `snapread ocr --json <img>` | 只做 OCR |
| `snapread translate --json --to zh-CN <text\|->` | 只做翻译 |
| `snapread annotate <in> <out>` | 走当前标注后端 |
| `snapread doctor` | 打印探测结果、选中适配器、依赖状态 |
| `snapread config path\|validate` | 配置定位/校验 |
| `snapread selftest` | 无界面自检 |

退出码：0 成功，2 用户取消，1 失败。

## Core 抽象

```rust
trait CaptureBackend {
    fn name(&self) -> &str;
    fn probe(&self) -> Capabilities; // region/window/full/scroll/host_annotate
    fn capture(&self, req: &CaptureRequest) -> Result<CaptureOutput>;
} // CaptureOutput { path, annotated: bool }

trait AnnotateBackend { fn annotate(&self, img: &Path) -> Result<PathBuf>; }
trait OcrEngine       { fn recognize(&self, img: &Path) -> Result<OcrResult>; }
trait TranslateEngine { fn translate(&self, req: &TranslateRequest) -> Result<Translation>; }
trait Panel           { fn show(&self, model: PanelModel) -> Result<PanelOutcome>; }
```

数据契约（与 gradia-capture 对齐）：

```
OcrResult   { ok, engine, ms, text, lines: [{text, score}], error?, detail? }
Translation { original, translation, engine, target_lang, error? }
```

`Pipeline` 由 `resolve()` 按配置 + 探测组装 trait 对象，失败按降级顺序换下一个。

## Capture 适配器

| 适配器 | 探测条件 | 机制 | 宿主标注 |
|---|---|---|---|
| `capture-dms` | `HYPRLAND_INSTANCE_SIGNATURE` 或 DMS 支持的其他合成器，且 `dms screenshot --help` 成功 | `dms screenshot {mode} --dir {dir} --filename {name} --no-notify --no-clipboard`；标注时 mode=`draw` | ✅ |
| `capture-grim` | PATH 有 `grim`+`slurp` | region `grim -g "$(slurp -o)" {out}`；window `hyprctl activewindow -j` 取几何 → `grim -g`；full `grim {out}` | ❌ |
| `capture-portal` | `org.freedesktop.portal.Screenshot` 可用 | D-Bus `Screenshot(interactive=true)` → uri | ❌ |
| `capture-gnome` | `XDG_CURRENT_DESKTOP=GNOME` | `org.gnome.Shell.Screenshot` SelectArea + ScreenshotArea | ❌ |
| `capture-macos` | target_os = macos | `screencapture -i -W {out}` | ✅ |
| `capture-win` | target_os = windows | `explorer ms-screenclip:` 后读剪贴板/截图目录 | ✅ |
| `capture-x11` | `DISPLAY` 且无 Wayland | maim / scrot | ❌ |

统一契约：成功 = 退出码 0 且 `{out}` 存在；取消（无文件）→ `ExitCode::Canceled`。
自动顺序：dms → portal → grim → x11；`capture.backend` 可写死覆盖。
Hyprland 0.55：用 grim 需要 `hl.permission("/usr/bin/grim", "screencopy", "allow")`；用 `dms screenshot` 不需要。

## Annotate（显式开关）

```toml
[annotate]
backend = "auto"           # auto | host | external | builtin | none
order = ["host", "external", "builtin"]
external_command = "satty --filename {in} --output-filename {out} --fullscreen"
```

| backend | 行为 |
|---|---|
| `host` | 只用宿主标注（DMS draw / GNOME 扩展 / macOS `screencapture -i` / Windows Snipping Tool）；不支持直接报错 |
| `external` | 只用配置的外部命令，模板占位符 `{in}` `{out}` |
| `builtin` | 只用自研 `snapread-annotate`（M4） |
| `none` | 不标注 |
| `auto` | 按 `order` 选第一个可用 |

默认：Hyprland+DMS → host；wlroots 无 DMS → external(satty)；GNOME → host(扩展) 或 none；macOS/Windows → host。

自研标注器（M4）：`snapread-annotate --input in.png --output out.png`，GTK4 + Cairo/GSK，
wlroots 用 gtk4-layer-shell，GNOME 用普通全屏窗；形状模型 `enum Shape` + undo/redo 栈。

## OCR

| 引擎 | 说明 | 平台 |
|---|---|---|
| `rapidocr_py`（Linux 默认） | 子进程 `~/.local/share/snapread/venv/bin/python ocr_helper.py --json <img>`（venv 由 `scripts/install.sh` 自动创建） | 有 Python 的平台 |
| `llm` | OpenAI 兼容 vision，HTTP | 全平台 |
| `vision_macos` | Vision `VNRecognizeTextRequest` | macOS（M4） |
| `winrt` | Windows.Media.Ocr | Windows（M4） |

OCR 输入 = 标注阶段输出的图（标注了就是标注后，没标注就是原图）。
配置：`engine`、`order`、`rapidocr_python`、`rapidocr_helper`、`lang`、`timeout_ms`、LLM 各项。

## 翻译

| 引擎 | 机制 |
|---|---|
| `google` | 免 key 接口 `translate.googleapis.com/translate_a/single?client=gtx`，支持代理 |
| `llm` | OpenAI 兼容；`inherit` 时若 OCR 也是 llm，单请求同时返回原文+译文 |
| `inherit` | 继承 OCR LLM 配置；OCR 非 llm 时回退 google |

目标语言 12 种：zh-CN、zh-TW、en、ja、ko、fr、de、es、ru、pt、it、ar。
代理 `system|direct|custom` 每后端独立。翻译失败保留 OCR 原文并显示原因。

## 结果面板

- 默认 `panel.backend = auto` 选择 `panel-gtk-window`（普通 xdg-shell 顶层浮动窗，拖动/浮动/焦点/位置交给合成器，只记忆宽高）；`panel-gtk-layer`（显式 `gtk-layer`：wlroots layer-shell + 绝对指针 1:1 margin 拖动 + 位置记忆）保留。
- 标题栏可拖动；顶部：OCR 引擎下拉、翻译引擎下拉、目标语言下拉、重新识别；
  正文左右两个独立滚动的可选中文本视图（原文/译文）；底部：复制原文、复制译文；加载指示；错误条。
- Ctrl+C 复制选中；Esc 关闭；自动复制按配置；尺寸存 `state.json`（普通窗口不再记忆位置）。
- 主题读 DMS 生成的 `~/.config/gtk-4.0/dank-colors.css`，缺失用默认。
- i18n：内置 zh_CN + en。

## 配置示例

```toml
[capture]
backend = "auto"            # auto | dms | grim | portal | gnome | macos | win | x11
annotate_mode = false

[annotate]
backend = "auto"            # auto | host | external | builtin | none
order = ["host", "external", "builtin"]
external_command = "satty --filename {in} --output-filename {out} --fullscreen"

[ocr]
engine = "rapidocr_py"
rapidocr_python = "~/.local/share/snapread/venv/bin/python"
rapidocr_helper = "~/.local/share/snapread/ocr_helper.py"
lang = "ch"
timeout_ms = 20000
[ocr.llm]
base_url = "https://api.deepseek.com"
endpoint = "/chat/completions"
model = ""
api_key_env = "DEEPSEEK_API_KEY"
proxy_mode = "system"
proxy = ""

[translate]
engine = "inherit"
target_lang = "zh-CN"
[translate.google]
proxy_mode = "system"
[translate.llm]

[panel]
backend = "auto"
remember_position = true
copy_mode = "both"

[notify]
enabled = true

[general]
lang = ""
```

## 路径

- 配置：`$XDG_CONFIG_HOME/snapread/config.toml`（默认 `~/.config/snapread/config.toml`）
- 状态：`$XDG_STATE_HOME/snapread/state.json`（默认 `~/.local/state/snapread/state.json`）
- 临时图：`$XDG_RUNTIME_DIR/snapread/capture-<ts>.png`，结束删除，保留最近 3 张
- 二进制安装：`~/.local/bin/snapread`

## 键位

Hyprland：`~/.config/hypr/custom.lua`
```lua
hl.unbind("Print")
hl.bind("Print", hl.dsp.exec_cmd("snapread capture region"))
```
（`Ctrl+Print` / `Alt+Print` 不动。）

## M0 契约验证结论

完整实测记录见 `docs/contract-dms.md`。要点：

- `dms screenshot full --dir <dir> --filename probe.png --no-notify --no-clipboard --json` 成功时退出码 0，
  文件精确写到 `<dir>/probe.png`，stdout JSON 字段为 `status/path/width/height/scale/mime`；
  不带 `--json` 时 stdout 只输出文件绝对路径。
- 失败时（如 Wayland 连接失败）退出码 1 且不生成文件；带 `--json` 时 stdout 为
  `{"status":"error","error":"..."}`，不带时 stderr 输出 `Error: ...`。
- `dms screenshot draw` 人工实测：成功时退出码 0 且精确写到 `--dir/--filename` 指定路径；**Esc 取消也是退出码 0 且不写文件**；
  文件落盘比进程退出晚约 10ms，因此适配器在进程退出后轮询等待最多 2s 再判定取消；`draw` 传 `--json` 会直接 rc=1 报错。
- `dms screenshot region` / `scroll` 为交互模式，本轮未运行，取消退出码待人工验证。
- 环境：`dms` 在 `/usr/bin/dms`；`grim`、`slurp`、`satty` 未安装；Hyprland 0.55.2；
  DSH shell 默认未导出 `WAYLAND_DISPLAY` 与 `HYPRLAND_INSTANCE_SIGNATURE`，调用 dms 前需确保两者存在。

## 里程碑

| 阶段 | 内容 | 验收 |
|---|---|---|
| M0 契约验证 | 实测 `dms screenshot full --dir/--filename` 等非交互模式；`region --json` 字段；取消退出码；grim 权限 | 结论写入本文档 |
| M1 核心+CLI | config、capture-dms、ocr-rapidocr-py、ocr-llm、translate-google、translate-llm；`snapread capture` 输出文本 | 拿到中英原文+译文；`doctor` 正常 |
| M2 面板 | panel-gtk-layer：并排、下拉、重新识别、复制、位置记忆、加载、错误 | 弹面板可拖动、可复制、位置记住 |
| M3 收尾 | annotate 开关、notify、i18n、键位、selftest、安装 | Print 一键全流程 |
| M4 可选 | capture-grim/portal、annotate builtin、GNOME/macOS/Windows 适配器 | 逐平台验收 |

依赖：M2 前 `sudo apt install libgtk-4-dev libgtk4-layer-shell-dev`。

## 风险与对策

| 风险 | 对策 |
|---|---|
| DMS 改 `dms screenshot` 参数 | 配置换 capture-grim |
| DMS 重写 `binds.lua` | 键位只写 `custom.lua` |
| Hyprland screencopy 权限 | 优先 dms screenshot；grim 加 `hl.permission` |
| Python venv 丢失 | `scripts/install.sh` 自动创建；README 给手动建 venv 命令；M4 Rust OCR |
| GNOME 无 layer-shell | panel-gtk-window |
| 许可 | 不抄 Satty（MPL-2.0）/ DMS 代码 |
