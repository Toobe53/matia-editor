#!/usr/bin/env bash
# G2b：静态规则门（ADR-0002 / 开发规范 §5 §8 §14）
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
python3 tools/check-code-rules.py
