# snapread

snapread is a cross-platform screenshot, annotation, OCR, translation, and result-panel tool written in Rust.

snapread 是一个跨平台截图、标注、OCR、翻译与结果面板工具, 面向 Hyprland + DMS 首先落地, 架构上支持 GNOME、KDE、macOS 与 Windows 适配。完整方案与决策记录见 `docs/plan.md`。

## 当前状态

- M0 契约验证已完成, 实测结论见 `docs/contract-dms.md`。
- M1 核心与 CLI 已完成, 验证记录见 `docs/m1-verification.md`。当前可用能力:
  - 配置加载与校验, 配置文件路径定位。
  - capture-dms 抓图适配器, 支持 `region`、`window`、`full`、`all`、`draw`、`last`、`scroll` 模式。
  - OCR: `rapidocr_py` (Python helper) 与 `llm` (OpenAI 兼容 HTTP 接口)。
  - 翻译: `google`、`llm` 与 `inherit`。
  - 标注: `host` (DMS 宿主标注, 仅抓图阶段可用)、`external` (外部命令模板)、`none`; `builtin` 后端目前返回未实现错误。
  - CLI 命令 `capture`、`ocr`、`translate`、`annotate`、`doctor`、`config`、`selftest`。
  - `snapread capture` 默认弹出 GTK4 结果面板（`--no-panel` / `SNAPREAD_NO_PANEL` / `--json` 时输出到 stdout）。
- M2 面板已完成: `snapread-panel` crate（gtk4 0.11 + gtk4-layer-shell 0.8），layer-shell 与普通窗自动选择、并排文本、引擎/语言下拉、重新识别、复制、位置记忆、错误条；验证记录见 `docs/m2-verification.md`（GUI 交互待人工验证）。
- M3 收尾待做: 标注开关完整接入、通知、i18n 收尾、键位与安装流程完善。
- M4 可选适配器待做: capture-gnome/macos/win、builtin 标注器、macOS/Windows OCR 等 (capture-grim/portal/x11 已在 M1b 实现)。

## 架构简述

```
键位 (custom.lua: Print)
  └─ snapread capture region
       ├─ config.toml + state.json
       ├─ capture adapter   -> PNG 路径
       ├─ annotate adapter  -> PNG 路径 (host/external/builtin/none)
       ├─ ocr adapter       -> OcrResult
       ├─ translate adapter -> Translation
       ├─ panel adapter     -> 结果面板 (M2)
       └─ notify adapter    -> 通知 (M3)
```

- `crates/snapread-core`: 无平台依赖的 core, 包含 pipeline、trait、配置、i18n 与错误类型。
- `crates/snapread-adapters`: 平台与外部依赖适配器, 包含 `capture_dms`、`ocr_rapidocr_py`、`ocr_llm`、`translate_google`、`translate_llm`、`annotate`。
- `crates/snapread-cli`: `snapread` 二进制入口。
- `python/ocr_helper.py`: RapidOCR 独立命令行助手, 通过 stdout JSON 与 Rust 交互。
- 平台差异只放在适配器中; 外部交互仅使用命令行 + 文件/JSON 与 HTTP, 不 import/link 宿主私有 API。
- OCR 输入为标注后的图 (若发生标注) 否则为原图。数据契约与 gradia-capture 对齐:
  `OcrResult { ok, engine, ms, text, lines: [{text, score}], error?, detail? }` 与
  `Translation { original, translation, engine, target_lang, error? }`。

## 构建

需要 Rust 工具链。

```bash
cargo build --release
```

产物为 `target/release/snapread`。开发检查:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## 安装

使用仓库内安装脚本, 无需 sudo, 可重复执行:

```bash
scripts/install.sh
```

脚本默认 `PREFIX=$HOME`, 执行 `cargo build --release` 后安装:

- 二进制: `$PREFIX/.local/bin/snapread` (权限 755)
- OCR helper: `$PREFIX/.local/share/snapread/ocr_helper.py` (权限 644)
- 创建配置目录 `$PREFIX/.config/snapread` 与状态目录 `$PREFIX/.local/state/snapread`
- RapidOCR venv: `$PREFIX/.local/share/snapread/venv`; 不存在时自动创建 (优先 `uv`, 无 `uv` 时回退 `python3 -m venv`), 失败只打印手动步骤, 不视为安装失败
- 设置 `SNAPREAD_SKIP_VENV=1` 可跳过 venv 自动创建 (供测试或无网环境使用), 脚本会打印跳过提示

可通过 `PREFIX=/some/prefix scripts/install.sh` 覆盖安装前缀; 使用自定义 `PREFIX` 时需相应调整配置中的 `ocr.rapidocr_python` 路径。确保 `~/.local/bin` 在 `PATH` 中。

如需使用示例配置:

```bash
mkdir -p ~/.config/snapread
cp config.example.toml ~/.config/snapread/config.toml
```

## 用法

| 命令 | 用途 |
|---|---|
| `snapread capture [region\|window\|full\|all\|draw\|last\|scroll]` | 完整流水线: 抓图 -> 标注 -> OCR -> 翻译, 默认 `region` |
| `snapread ocr [--json] <img>` | 只做 OCR |
| `snapread translate [--json] [--to zh-CN] <text\|->` | 只做翻译; 文本为 `-` 或省略时从 stdin 读取 |
| `snapread annotate <in> <out>` | 走当前标注后端 (host 仅抓图阶段可用) |
| `snapread doctor` | 打印探测结果、选中适配器与依赖状态 |
| `snapread config path\|validate` | 配置定位与校验 |
| `snapread selftest [<img>]` | 无界面自检; 提供测试图时执行 OCR 自检 |

`snapread capture` 还支持 `--json`、`--to <目标语言>`、`--out-dir <目录>`。常见示例:

```bash
snapread capture region
snapread capture full --out-dir /tmp/snapread --json
snapread ocr --json shot.png
snapread translate --json --to zh-CN "hello"
echo "hello" | snapread translate --to zh-CN -
snapread annotate in.png out.png
snapread doctor
snapread config path
snapread config validate
snapread selftest path/to/test.png
```

也可以使用自检脚本 `scripts/selftest.sh [测试图路径]`, 它会优先使用 `$PREFIX/.local/bin/snapread`, 否则使用 `PATH` 中的 `snapread`。

退出码:

- `0`: 成功。
- `2`: 用户取消 (例如抓图无输出文件)。
- `1`: 失败 (配置错误、依赖缺失、后端/网络/解析错误等; `capture` 中翻译失败会保留原文并返回 1)。

## 配置

完整配置项与中文注释见仓库根目录的 `config.example.toml`。默认配置路径为 `$XDG_CONFIG_HOME/snapread/config.toml` (通常 `~/.config/snapread/config.toml`); 配置文件不存在时使用默认值。状态文件为 `$XDG_STATE_HOME/snapread/state.json` (通常 `~/.local/state/snapread/state.json`)。临时截图目录为 `$XDG_RUNTIME_DIR/snapread/` (未设置时使用系统临时目录下的 `snapread/`), 结束时清理并保留最近 3 张。

配置分组包括 `[capture]`、`[annotate]`、`[ocr]`、`[ocr.llm]`、`[translate]`、`[translate.google]`、`[translate.llm]`、`[panel]`、`[notify]`、`[general]`。支持的目标语言为 `zh-CN`、`zh-TW`、`en`、`ja`、`ko`、`fr`、`de`、`es`、`ru`、`pt`、`it`、`ar`。修改后可运行:

```bash
snapread config path
snapread config validate
snapread doctor
```

## OCR helper 与 venv

默认 RapidOCR 解释器路径为 snapread 自己的 `~/.local/share/snapread/venv/bin/python`。安装脚本会把仓库内的 `python/ocr_helper.py` 安装到 `~/.local/share/snapread/ocr_helper.py`, 并在 venv 不存在时自动创建、安装 `rapidocr` 与 `onnxruntime`; 两个路径分别对应配置项 `ocr.rapidocr_python` 与 `ocr.rapidocr_helper`。

脚本优先使用 `uv`; 没有 `uv` 时回退到 `python3 -m venv`。自动创建失败只会打印手动步骤, 不会让安装失败。`SNAPREAD_SKIP_VENV=1 scripts/install.sh` 可跳过自动创建 (供测试或无网环境使用)。 创建时显式指定系统 `python3` (3.13): `uv venv` 默认可能选到更新的 Python (如 3.14), 而 onnxruntime 目前没有对应 wheel。

也可手动创建 venv。使用 `uv`:

```bash
uv venv --python python3 ~/.local/share/snapread/venv
uv pip install --python ~/.local/share/snapread/venv/bin/python rapidocr onnxruntime
```

或使用 `python3 -m venv`:

```bash
python3 -m venv ~/.local/share/snapread/venv
~/.local/share/snapread/venv/bin/pip install rapidocr onnxruntime
```

验证:

```bash
~/.local/share/snapread/venv/bin/python -c "import rapidocr"
snapread doctor
```

`snapread doctor` 的依赖检查会显示 `rapidocr python` 与 `ocr_helper` 是否存在。若使用其他 Python 环境, 在 `config.toml` 中修改 `ocr.rapidocr_python` 或 `ocr.rapidocr_helper`。

## Hyprland 键位

在 `~/.config/hypr/custom.lua` 中只修改 `Print` 键, 不要改动 DMS 默认的 `Ctrl+Print` / `Alt+Print`:

```lua
hl.unbind("Print")
hl.bind("Print", hl.dsp.exec_cmd("snapread capture region"))
```

注意 DMS 可能重写 `binds.lua`, 因此键位应写在 `custom.lua`。当前默认使用 `dms screenshot`, 不需要额外 screencopy 权限; 若以后改用 grim 后端, Hyprland 0.55 需要类似:

```lua
hl.permission("/usr/bin/grim", "screencopy", "allow")
```

## 平台适配器矩阵

| 类别 | 适配器 | 平台/条件 | 状态 | 说明 |
|---|---|---|---|---|
| capture | `dms` | Hyprland + DMS | M1 已实现 | `dms screenshot`, 支持宿主标注 `draw` |
| capture | `grim` | wlroots 且 PATH 有 `grim` + `slurp` | M1b 已实现 | 需配置 Hyprland screencopy 权限 |
| capture | `portal` | `org.freedesktop.portal.Screenshot` 可用 | M1b 已实现 | gdbus 调用，未经真实弹窗验证 |
| capture | `gnome` | GNOME | M4 | `org.gnome.Shell.Screenshot` |
| capture | `x11` | X11 且有 `maim`/`scrot` | M1b 已实现 | 非 Wayland 桌面 |
| capture | `macos` | macOS | M4 | `screencapture -i -W` |
| capture | `win` | Windows | M4 | `explorer ms-screenclip:` 等 |
| ocr | `rapidocr_py` | 有 Python 的平台 (Linux 默认) | M1 已实现 | 调用 venv 中的 `ocr_helper.py` |
| ocr | `llm` | 全平台 | M1 已实现 | OpenAI 兼容 vision HTTP 接口 |
| ocr | `vision_macos` | macOS | M4 | Apple Vision 文本识别 |
| ocr | `winrt` | Windows | M4 | Windows.Media.Ocr |
| translate | `google` | 全平台 | M1 已实现 | 免 key 接口, 支持代理配置 |
| translate | `llm` | 全平台 | M1 已实现 | OpenAI 兼容接口, 可继承 OCR LLM 配置 |
| translate | `inherit` | 全平台 | M1 已实现 | OCR 为 llm 时继承, 否则回退 google |
| annotate | `host` | 支持宿主标注的抓图后端 | M1 部分实现 | 当前仅 DMS draw 模式 |
| annotate | `external` | 全平台 | M1 已实现 | 命令模板占位符 `{in}` `{out}` |
| annotate | `builtin` | 全平台 | M4 | 自研 `snapread-annotate` |
| annotate | `none` | 全平台 | M1 已实现 | 不标注 |
| panel | `gtk-layer` | wlroots | M2 | layer-shell 面板, 位置记忆 |
| panel | `gtk-window` | 其他桌面 | M2 | 普通浮动窗 |
| notify | `freedesktop` / `macos` / `win` | 对应平台 | M3/M4 | 桌面通知 |

`auto` 模式会按可用性与配置顺序选择并降级; `capture.backend`、`annotate.backend`、`ocr.engine`、`translate.engine`、`panel.backend` 可写死覆盖。

## 许可

本项目使用 MIT 许可, 详见 `LICENSE`。实现时不得复制 Satty (MPL-2.0) 或 DMS (内嵌 QML) 的代码, 仅参考交互设计。