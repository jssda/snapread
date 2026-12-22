#!/usr/bin/env bash
# snapread 安装脚本: 构建 release 二进制并安装到用户目录, 无需 sudo, 可重复执行.
set -euo pipefail

PREFIX=${PREFIX:-$HOME}
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

echo "==> 构建 release 二进制"
cargo build --release

BIN_DIR="$PREFIX/.local/bin"
SHARE_DIR="$PREFIX/.local/share/snapread"
CONFIG_DIR="$PREFIX/.config/snapread"
STATE_DIR="$PREFIX/.local/state/snapread"

echo "==> 安装二进制到 $BIN_DIR/snapread"
install -Dm755 target/release/snapread "$BIN_DIR/snapread"

echo "==> 安装 OCR helper 到 $SHARE_DIR/ocr_helper.py"
install -Dm644 python/ocr_helper.py "$SHARE_DIR/ocr_helper.py"

echo "==> 创建配置目录与状态目录"
mkdir -p "$CONFIG_DIR" "$STATE_DIR"

VENV_PY="$HOME/.local/share/gradia-capture/venv/bin/python"
if [ -x "$VENV_PY" ]; then
  echo "==> RapidOCR venv 存在: $VENV_PY"
else
  echo "警告: 未找到 RapidOCR venv: $VENV_PY" >&2
  echo "  可用 uv 创建并安装 rapidocr:" >&2
  echo "    uv venv ~/.local/share/gradia-capture/venv" >&2
  echo "    uv pip install --python ~/.local/share/gradia-capture/venv/bin/python rapidocr onnxruntime" >&2
  echo "  也可以在 config.toml 中修改 ocr.rapidocr_python 指向已有 Python 环境." >&2
fi

echo "==> 安装完成"
echo "  二进制: $BIN_DIR/snapread"
echo "  OCR helper: $SHARE_DIR/ocr_helper.py"
echo "  配置目录: $CONFIG_DIR (示例配置见 $ROOT/config.example.toml)"
echo "  状态目录: $STATE_DIR"
if ! command -v snapread >/dev/null 2>&1; then
  echo "提示: 如 $BIN_DIR 不在 PATH 中, 请将其加入 PATH."
fi
