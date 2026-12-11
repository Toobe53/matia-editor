#!/usr/bin/env bash
# 崩溃栈还原（ADR-0009 / ED33）
set -uo pipefail
CRASH="${1:?用法: symbolize.sh <crash.log> <symbol-dir>}"
SYM="${2:?缺少符号目录}"
[ -f "$CRASH" ] || { echo "FAIL: 找不到 $CRASH"; exit 2; }
[ -d "$SYM" ] || { echo "FAIL: 找不到符号目录 $SYM"; exit 2; }
if command -v atos >/dev/null 2>&1; then
  BIN="$(find "$SYM" -name '*.dSYM' -maxdepth 2 | head -1)"
  ADDRS=$(grep -oE '0x[0-9a-f]{6,}' "$CRASH" | sort -u | tr '\n' ' ')
  [ -n "$ADDRS" ] && atos -o "$BIN/Contents/Resources/DWARF/matia" -arch arm64 $ADDRS || echo "无地址可还原"
elif command -v addr2line >/dev/null 2>&1; then
  BIN="$(find "$SYM" -name 'matia' -type f | head -1)"
  grep -oE '0x[0-9a-f]{6,}' "$CRASH" | sort -u | xargs -r addr2line -e "$BIN" -f -C
else
  echo "FAIL: 需要 atos(macOS) 或 addr2line(Linux)"
  exit 2
fi
