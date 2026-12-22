# M0 契约验证：dms screenshot / 环境事实

验证日期：2026-12-22。环境为 DSH 工作树沙箱 shell；主检出与 `~/.config` 未修改。

> 历史说明: 本记录验证时默认 RapidOCR 解释器仍指向借用的 `~/.local/share/gradia-capture/venv/bin/python`; 当前默认值已改为 snapread 自己的 `~/.local/share/snapread/venv/bin/python`, 由 `scripts/install.sh` 自动创建, 下文出现的 gradia-capture 路径仅反映当时环境。

## 1. `dms screenshot --help`

`dms screenshot` 可用子命令：`all`、`draw`、`full`、`last`、`list`、`output`、`region`、`scroll`、`window`。

与 snapread 相关的参数：

| 参数 | 说明 |
|---|---|
| `-d, --dir string` | 输出目录 |
| `--filename string` | 输出文件名（空则自动生成） |
| `--json` | stdout 打印捕获元数据 JSON |
| `--no-notify` | 不显示通知 |
| `--no-clipboard` | 不写剪贴板 |
| `--no-file` | 不保存文件（仅剪贴板） |
| `--no-confirm` | region 模式松开鼠标即捕获 |
| `--annotate` | region 模式保存前进入绘制 |
| `--cursor on/off` | 是否包含光标（默认 off） |
| `-f, --format` / `-q, --quality` | png/jpg/ppm 与 JPEG 质量 |
| `-o, --output` | `output` 模式的输出名 |
| `-g, --geometry` | 只输出选区几何，不截图 |
| `--stdout` | 图片写到 stdout |
| `--allow-multiple` | 跳过单选择器守卫 |
| `--reset` | 清空 last region 预选 |
| `--hud` | 选区 HUD 缩放 |
| `-c, --config` | 覆盖 UI 配置目录（env `DMS_SHELL_DIR`） |

`dms screenshot draw --help`：用法 `dms screenshot draw [flags]`，自身只有 `-h`，其余全局参数同上。
说明：冻结屏幕、选区内就地标注、Enter 按常规 clipboard/file/notify 标志保存，Esc 取消；
需要运行中的 DMS shell，否则回退普通 region 选择器。

注意：`dms --version` 不存在，版本命令是 `dms version`。

## 2. 非交互实测：`dms screenshot full`

### 2.1 环境前提（重要）

DSH shell 默认没有导出 `WAYLAND_DISPLAY` 与 `HYPRLAND_INSTANCE_SIGNATURE`，
尽管 `/run/user/1000/wayland-1` 与 `/run/user/1000/hypr/<sig>/` 实际存在：

- 未设置时：`dms screenshot full ...` 退出码 1。
  - 带 `--json`：stdout 为 `{"status":"error","error":"wayland connect: dial unix /run/user/1000/wayland-0: connect: no such file or directory"}`，stderr 为空，不生成文件。
  - 不带 `--json`：stdout 为空，stderr 为 `Error: wayland connect: dial unix /run/user/1000/wayland-0: connect: no such file or directory`，不生成文件。
- 显式设置 `WAYLAND_DISPLAY=wayland-1` 与 `HYPRLAND_INSTANCE_SIGNATURE=<hypr 目录名>` 后成功。

### 2.2 带 `--json`（成功）

命令：

```bash
WAYLAND_DISPLAY=wayland-1 HYPRLAND_INSTANCE_SIGNATURE=<sig> \
  dms screenshot full --dir <dir> --filename probe.png --no-notify --no-clipboard --json
```

结果：

- 退出码 0。
- 文件精确写到 `<dir>/probe.png`（未改名、未加时间戳），PNG 2560x1440 RGB。
- stdout 单行 JSON，字段：

```json
{"status":"success","path":"<dir>/probe.png","width":2560,"height":1440,"scale":1,"mime":"image/png"}
```

- stderr 为空。

### 2.3 不带 `--json`（成功）

同一命令去掉 `--json`：

- 退出码 0。
- 文件精确写到 `<dir>/probe2.png`。
- stdout 为一行绝对路径 `<dir>/probe2.png`。
- stderr 为空。

## 3. 取消与失败

- 交互式 `region` / `draw` / `scroll` 本轮未运行（禁止交互式 GUI 覆盖层），取消路径待人工验证：
  按 Esc 后退出码、是否输出文件、是否打印 JSON 需要人工实测。
- 非交互失败样本：Wayland 连接失败时退出码 1，无文件；带 `--json` 时 stdout 为
  `{"status":"error","error":"..."}`。
- 实现约定（按任务要求）：无输出文件（无论退出码）按用户取消映射为退出码 2；
  有文件但退出码非 0 按失败映射为退出码 1；超时按失败映射为退出码 1。

## 4. 环境事实

| 项 | 结果 |
|---|---|
| `dms` | `/usr/bin/dms`（Go 二进制；`dms version` 可用） |
| `grim` | 未安装 |
| `slurp` | 未安装 |
| `satty` | 未安装 |
| `hyprctl` | `/usr/bin/hyprctl` |
| Hyprland | `0.55.2`（`hyprctl version` 需 `HYPRLAND_INSTANCE_SIGNATURE`；ABI `39d7e209..._aq_0.11_hu_0.13_hg_0.5_hc_0.1_hlg_0.6`） |
| `XDG_CURRENT_DESKTOP` | `Hyprland` |
| `XDG_SESSION_TYPE` | `wayland` |
| `XDG_RUNTIME_DIR` | `/run/user/1000`（含 `wayland-1`） |
| RapidOCR venv | `~/.local/share/gradia-capture/venv/bin/python` 存在，`rapidocr` 可导入（Python 3.13.5） |
| 默认 `ocr_helper.py` 安装位置 | `~/.local/share/snapread/ocr_helper.py` 当前不存在（仓库内提供 `python/ocr_helper.py`） |
| 测试图 | `~/project/gradia-capture/docs/screenshots/result-panel-ocr.png` 存在 |

## 5. 待人工验证

- `dms screenshot region`、`dms screenshot draw` 的交互流程与 Esc 取消退出码/输出。
- 宿主标注（draw）后的 PNG 是否直接写入 `--dir/--filename` 指定路径。
- DMS 在真实桌面会话（已导出完整 Wayland/Hyprland 环境变量）下由 `snapread capture region` 调用。
