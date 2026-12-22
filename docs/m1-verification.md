# M1 验证记录

验证日期：2026-12-22。工作树：`hermes-dsh-m0-m1-core-e4c5`。

> 历史说明: 本记录验证时默认 RapidOCR 解释器仍指向借用的 `~/.local/share/gradia-capture/venv/bin/python`; 当前默认值已改为 snapread 自己的 `~/.local/share/snapread/venv/bin/python`, 由 `scripts/install.sh` 自动创建, 下文出现的 gradia-capture 路径仅反映当时环境。

## 构建与测试

- `cargo fmt --check`：通过。
- `cargo clippy --all-targets -- -D warnings`：通过。
- `cargo test`：76 个测试全部通过（snapread-core 34，snapread-adapters 42，snapread-cli 0）。
  沙箱环境 `TMPDIR` 默认只读，运行时将 `TMPDIR` 指向工作树内 `target/tmp`；
  `CARGO_HOME` 指向工作树内 `target/cargo-home` 以避免写入只读的 `~/.cargo`。

## `snapread doctor`

默认配置（`~/.config/snapread/config.toml` 不存在，使用默认值）：

```
snapread doctor (zh_CN)
XDG_CURRENT_DESKTOP: Hyprland
HYPRLAND_INSTANCE_SIGNATURE: <unset>
配置文件: ~/.config/snapread/config.toml (不存在（使用默认值）)
capture 后端: dms
annotate 后端: host
ocr 后端: rapidocr_py
translate 后端: google (configured=inherit)
依赖检查:
  dms: 存在 (/usr/bin/dms)
  grim: 缺失
  slurp: 缺失
  rapidocr python: ~/.local/share/gradia-capture/venv/bin/python (存在)
  ocr_helper: ~/.local/share/snapread/ocr_helper.py (缺失)
  annotate external command: 缺失
```

使用工作树内临时配置（`XDG_CONFIG_HOME` 指向工作树，`ocr.rapidocr_helper` 指向仓库 `python/ocr_helper.py`）时
`ocr_helper` 显示存在。

## 真实 OCR

测试图：`~/project/gradia-capture/docs/screenshots/result-panel-ocr.png`。
通过 `XDG_CONFIG_HOME` 指向工作树内临时配置，将 `ocr.rapidocr_helper` 指向仓库 `python/ocr_helper.py`；
RapidOCR venv `~/.local/share/gradia-capture/venv/bin/python` 存在。

`snapread ocr --json <img>`：退出码 0，`ok=true`，`engine=rapidocr`，识别到 17 行。
前两行文字：

```
文字识别
x
```

`snapread selftest <img>` 同样通过；`snapread selftest`（无图）输出跳过提示并退出 0。

## 真实抓图与流水线

环境显式补充 `WAYLAND_DISPLAY=wayland-1` 与 `HYPRLAND_INSTANCE_SIGNATURE=<hypr 目录名>` 后执行：

```bash
snapread capture full --out-dir <工作树>/.m1-verify/out
```

- 退出码 0。
- 生成文件：`<工作树>/.m1-verify/out/capture-1797927758662.png`（PNG 2560x1440 RGB）。
- 流水线完成 capture-dms -> OCR（rapidocr）-> translate（google），stdout 依次输出原文与译文。
- 未显式设置 Wayland 环境变量时 dms 失败且无文件，按契约映射为用户取消退出码 2。

## 真实 Google 翻译

`snapread translate --json --to zh-CN "hello"`：退出码 0，输出：

```json
{"original":"hello","translation":"你好","engine":"google","target_lang":"zh-CN"}
```

不支持的语言（如 `--to xx`）返回配置错误退出码 1。

## 未覆盖

- `dms screenshot region` / `draw` 交互流程、Esc 取消退出码、宿主标注输出路径需人工验证。
- LLM OCR / LLM 翻译只用本地 mock HTTP server 验证，未访问真实 LLM 服务。
