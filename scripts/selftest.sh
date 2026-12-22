#!/usr/bin/env bash
# snapread 自检脚本: 运行 doctor, 并在提供测试图时运行 selftest.
set -uo pipefail

PREFIX=${PREFIX:-$HOME}
BIN="$PREFIX/.local/bin/snapread"
if [ ! -x "$BIN" ]; then
  if command -v snapread >/dev/null 2>&1; then
    BIN="$(command -v snapread)"
  else
    echo "错误: 未找到 snapread ($PREFIX/.local/bin/snapread 不存在, PATH 中也未找到)" >&2
    exit 1
  fi
fi

if [ "$#" -gt 1 ]; then
  echo "用法: $0 [测试图路径]" >&2
  exit 1
fi

IMAGE="${1:-}"
echo "==> snapread: $BIN"

doctor_status=0
"$BIN" doctor || doctor_status=$?

selftest_run=0
selftest_status=0
if [ -n "$IMAGE" ]; then
  selftest_run=1
  echo "==> snapread selftest: $IMAGE"
  "$BIN" selftest "$IMAGE" || selftest_status=$?
fi

echo "==> 自检汇总"
if [ "$doctor_status" -eq 0 ]; then
  echo "  doctor: 通过"
else
  echo "  doctor: 失败 (退出码 $doctor_status)"
fi
if [ "$selftest_run" -eq 0 ]; then
  echo "  selftest: 跳过 (未提供测试图)"
elif [ "$selftest_status" -eq 0 ]; then
  echo "  selftest: 通过"
else
  echo "  selftest: 失败 (退出码 $selftest_status)"
fi

if [ "$doctor_status" -ne 0 ] || [ "$selftest_status" -ne 0 ]; then
  echo "结果: 失败"
  exit 1
fi
echo "结果: 通过"
exit 0
