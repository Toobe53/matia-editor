#!/usr/bin/env bash
# G6：差分测试（ADR-0004 / ADR-0012）
#   - 真实模式：用 xelatex 编译 .tex 得到 oracle，再与本引擎 PDF 比文本层
#   - 自测模式：--self-test 用合成数据验证整条链路（无需 TeX）
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if [ "${1:-}" = "--self-test" ]; then
  TMP="$(mktemp -d)"
  printf 'alpha beta gamma\n' > "$TMP/oracle.txt"
  printf 'alpha beta gamma\n' > "$TMP/matia.txt"
  echo "[self-test] 完全相同应通过："
  if ! bash tools/line-diff.sh "$TMP/oracle.txt" "$TMP/matia.txt" 2; then
    echo "self-test FAIL（相同输入却未通过）"; exit 1
  fi
  printf 'alpha beta\ngamma delta\n' > "$TMP/matia2.txt"
  echo "[self-test] 明显不同应失败："
  if bash tools/line-diff.sh "$TMP/oracle.txt" "$TMP/matia2.txt" 2; then
    echo "self-test FAIL（不同输入却通过）"; exit 1
  fi
  echo "self-test OK：链路可用（未调用 xelatex）"
  exit 0
fi

TEX="${1:?用法: diff-xelatex.sh <oracle.tex> <matia.pdf> | --self-test}"
PDF="${2:?缺少 matia.pdf}"
TOL="${3:-2}"

command -v xelatex >/dev/null 2>&1 || {
  echo "SKIP: 本机没有 xelatex，无法生成 oracle。CI 用 texlive-xetex 镜像执行。"
  echo "      可用 --self-test 验证脚本链路。"
  exit 0
}
command -v pdftotext >/dev/null 2>&1 || {
  echo "SKIP: 本机没有 pdftotext（poppler），无法提取文本层。"
  echo "      Ubuntu: apt-get install poppler-utils / macOS: brew install poppler"
  exit 0
}

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
BASE="$(basename "${TEX%.tex}")"

xelatex -interaction=nonstopmode -halt-on-error -output-directory "$TMP" "$TEX" >/dev/null || {
  echo "FAIL: xelatex 编译 oracle 失败"; exit 2; }
pdftotext -layout "$TMP/$BASE.pdf" "$TMP/oracle.txt"
pdftotext -layout "$PDF" "$TMP/matia.txt"

bash tools/line-diff.sh "$TMP/oracle.txt" "$TMP/matia.txt" "$TOL"
