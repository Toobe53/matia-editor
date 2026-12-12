#!/usr/bin/env bash
# 无人值守保险丝：杀掉跑飞的进程与清理残留探针。
#
# 起因：2026-12-12 一次 TD-23 死循环测试漏杀，跑了 4 小时 23 分（98.5% CPU）。
# 无人值守时没人会发现这种事。
#
# 用法：bash scripts/watchdog.sh            # 检查并报告
#       bash scripts/watchdog.sh --kill      # 检查并杀
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT"
KILL=0; [ "${1:-}" = "--kill" ] && KILL=1
LIMIT_MIN="${MATIA_WATCHDOG_MIN:-30}"
found=0

echo "== 1) 超过 ${LIMIT_MIN} 分钟的本仓进程 =="
while read -r pid etime cmd; do
  [ -z "$pid" ] && continue
  # etime 形如 04:23:40 或 12:34
  mins=$(echo "$etime" | awk -F'[-:]' '{if (NF==4) print $1*1440+$2*60+$3; else print $1*60+$2}')
  if [ "${mins:-0}" -gt "$LIMIT_MIN" ]; then
    found=1
    echo "  ⚠ PID $pid  已跑 $etime  $cmd"
    if [ "$KILL" = 1 ]; then kill -9 "$pid" 2>/dev/null && echo "    已杀"; fi
  fi
done < <(ps -eo pid,etime,command 2>/dev/null | grep -E "matia-cli|cargo (test|build|check|run)" | grep -v grep | grep -v watchdog)

echo "== 2) 残留的负控制探针 =="
probes=$(find crates -name '__r*_probe.rs' -o -name 'zz_diag_*.rs' 2>/dev/null)
if [ -n "$probes" ]; then
  found=1
  echo "$probes" | sed 's/^/  ⚠ 残留: /'
  if [ "$KILL" = 1 ]; then echo "$probes" | xargs rm -f && echo "    已删"; fi
else
  echo "  无残留"
fi

echo "== 3) 磁盘 =="
avail=$(df -k . | tail -1 | awk '{print $4}')
if [ "$avail" -lt 10485760 ]; then
  found=1; echo "  ⚠ 只剩 $((avail/1024)) MB（低于 10 GB）"
else
  echo "  ✅ $((avail/1024/1024)) GB 可用"
fi

[ "$found" = 1 ] && exit 1 || exit 0
