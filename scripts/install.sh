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
VENV_DIR="$SHARE_DIR/venv"
VENV_PY="$VENV_DIR/bin/python"

echo "==> 安装二进制到 $BIN_DIR/snapread"
install -Dm755 target/release/snapread "$BIN_DIR/snapread"

echo "==> 安装 OCR helper 到 $SHARE_DIR/ocr_helper.py"
install -Dm644 python/ocr_helper.py "$SHARE_DIR/ocr_helper.py"

echo "==> 创建配置目录与状态目录"
mkdir -p "$CONFIG_DIR" "$STATE_DIR"

print_venv_manual_steps() {
  echo "  可手动创建 RapidOCR venv:" >&2
  echo "    uv venv --python python3 \"$VENV_DIR\"" >&2
  echo "    uv pip install --python \"$VENV_PY\" rapidocr onnxruntime" >&2
  echo "  或使用 python3:" >&2
  echo "    python3 -m venv \"$VENV_DIR\"" >&2
  echo "    \"$VENV_DIR/bin/pip\" install rapidocr onnxruntime" >&2
  echo "  也可以在 config.toml 中修改 ocr.rapidocr_python 指向已有 Python 环境." >&2
}

if [ -x "$VENV_PY" ]; then
  echo "==> RapidOCR venv 存在: $VENV_PY"
elif [ "${SNAPREAD_SKIP_VENV:-}" = "1" ]; then
  echo "==> 已设置 SNAPREAD_SKIP_VENV=1, 跳过 RapidOCR venv 自动创建: $VENV_DIR"
else
  echo "==> 创建 RapidOCR venv 到 $VENV_DIR 并安装 rapidocr onnxruntime"
  venv_ok=0
  if command -v uv >/dev/null 2>&1; then
    echo "    使用 uv"
    if uv venv --python python3 "$VENV_DIR" && uv pip install --python "$VENV_PY" rapidocr onnxruntime; then
      venv_ok=1
    fi
  elif command -v python3 >/dev/null 2>&1; then
    echo "    使用 python3 -m venv"
    if python3 -m venv "$VENV_DIR" && "$VENV_DIR/bin/pip" install rapidocr onnxruntime; then
      venv_ok=1
    fi
  else
    echo "警告: 未找到 uv 或 python3, 无法自动创建 RapidOCR venv." >&2
  fi
  if [ "$venv_ok" -eq 1 ] && [ -x "$VENV_PY" ]; then
    echo "==> RapidOCR venv 已就绪: $VENV_PY"
  else
    echo "警告: RapidOCR venv 创建或依赖安装失败: $VENV_DIR" >&2
    print_venv_manual_steps
  fi
fi

echo "==> 安装完成"
echo "  二进制: $BIN_DIR/snapread"
echo "  OCR helper: $SHARE_DIR/ocr_helper.py"
echo "  配置目录: $CONFIG_DIR (示例配置见 $ROOT/config.example.toml)"
echo "  状态目录: $STATE_DIR"
if ! command -v snapread >/dev/null 2>&1; then
  echo "提示: 如 $BIN_DIR 不在 PATH 中, 请将其加入 PATH."
fi