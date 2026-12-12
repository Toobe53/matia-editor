#!/usr/bin/env bash
# 一键出样张（S1 = 3 页 A4 讲义）：PDF + HTML + SVG，栅格化供肉眼验收，
# 末尾对**成品 PDF** 做三项硬断言：页数、字形数、文本层。任一不符 exit 1。
#
# 用法：bash scripts/sample.sh [输入文本] [字体]
#   bash scripts/sample.sh                                  # 默认：3 页样张
#   bash scripts/sample.sh docs/sample/lesson.txt           # 旧 1 页样张仍可跑（下限降级为 1）
#
# 环境变量：
#   EXPORT_DIR       产物目录（默认 out/sample；多人并行请各自指定，如 EXPORT_DIR=out/w4）
#   MIN_PAGES        页数下限（默认 3；只对默认样张生效）
#   MIN_GLYPHS       字形数下限（默认 3000；只对默认样张生效）
#   MIN_TEXT_BYTES   文本层字节下限（默认 1000；只对默认样张生效）
#   STRICT_TEXT      1 = 把「文本层保真」也变成硬断言（默认 0，见下方 WARN 说明）
#
# 退出码：0 全过 / 1 断言不符 / 2 前置条件缺失（缺输入、缺字体、缺 pdfinfo/pdftotext）
#
# 为什么断言要从 PDF 读，而不是从排版日志读：
#   日志里的「N 页 / M 个字形」是引擎自己报的数，导出器写坏了也会照报。
#   这里全部重新从磁盘上的 PDF 提取：pdfinfo 取页数、内容流里 `[ ... ] TJ` 的
#   字形码个数取字形数（一字形一码）、pdftotext 取文本层。三者与日志无关，能独立证伪。
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT"

DEFAULT_IN="docs/sample/lesson-3p.txt"
IN="${1:-$DEFAULT_IN}"
FONT="${2:-assets/fonts/SourceHanSerifSC-Regular.otf}"
OUT="${EXPORT_DIR:-out/sample}"

fail() { echo "FAIL: $*" >&2; exit 1; }

echo "== 前置检查 =="
[ -f "$IN" ] || { echo "FAIL: 找不到输入 $IN" >&2; exit 2; }
[ -f "$FONT" ] || { echo "FAIL: 找不到字体 $FONT" >&2; exit 2; }
# 缺 poppler 必须明确失败：静默跳过正是 G6 曾经那种「假绿」。
missing=""
for t in pdfinfo pdftotext; do
  command -v "$t" >/dev/null 2>&1 || missing="$missing $t"
done
if [ -n "$missing" ]; then
  echo "FAIL: 缺少断言所需的工具：$missing" >&2
  echo "      S1 收官必须由 PDF 复算页数/字形数/文本层，不能跳过。" >&2
  echo "      安装：brew install poppler（Linux: apt install poppler-utils）" >&2
  exit 2
fi
if [ "$IN" = "$DEFAULT_IN" ]; then
  MIN_PAGES="${MIN_PAGES:-3}"
  MIN_GLYPHS="${MIN_GLYPHS:-3000}"
  MIN_TEXT_BYTES="${MIN_TEXT_BYTES:-1000}"
else
  # 旧 lesson.txt（1 页）等自定义输入：结构断言照跑，只是下限降到 1，避免误伤。
  MIN_PAGES="${MIN_PAGES:-1}"
  MIN_GLYPHS="${MIN_GLYPHS:-1}"
  MIN_TEXT_BYTES="${MIN_TEXT_BYTES:-1}"
  echo "NOTE: 非默认样张（${IN}）→ 页数/字形/文本层下限降级为 1（旧 lesson.txt 仍可用）"
fi
echo "  输入 $IN"
echo "  字体 $FONT"
echo "  产物 $OUT"
mkdir -p "$OUT"

echo "== 讲义（A4）=="
# 引擎日志照打，仅供对照；下面的断言不读它。
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}" \
  cargo run -q -p matia-cli -- typeset "$IN" --font "$FONT" --outdir "$OUT" || fail "排版/导出失败"

STEM="$(basename "${IN%.txt}")"
PDF="$OUT/$STEM.pdf"
[ -f "$PDF" ] || fail "导出器没写出 $PDF"
[ -s "$PDF" ] || fail "$PDF 是空文件"

echo "== 栅格化（供查看，可选）=="
if command -v pdftoppm >/dev/null 2>&1; then
  pdftoppm -png -r 100 "$PDF" "$OUT/page" >/dev/null 2>&1 \
    && echo "  已生成 $OUT/page-*.png" \
    || echo "  WARN: pdftoppm 失败（不影响断言）"
else
  echo "  SKIP: 无 pdftoppm（brew install poppler）——仅影响肉眼查看"
fi

# ---------- 断言取数：全部从成品 PDF 提取 ----------

# 页数（pdfinfo）
PAGES="$(pdfinfo "$PDF" 2>/dev/null | awk '$1=="Pages:"{print $2; exit}')"
[[ "$PAGES" =~ ^[0-9]+$ ]] || fail "pdfinfo 读不出页数（拿到：'$PAGES'）"

# 字形数：内容流里 `[...] TJ` 数组中的 <XX> 字形码个数（文本层一字形一实例一码，
# 因此等于排版实际落地的字形数）。内容流若是压缩的，先用 mutool/qpdf 展开；
# 两者都没有就明确失败——不猜数字，也不退回日志。
pdf_glyphs() {
  local pdf="$1" dec="" n=""
  # 注意：mutool/qpdf 按扩展名判断输出格式，临时文件必须带 .pdf，否则写出 0 字节。
  if command -v mutool >/dev/null 2>&1; then
    dec="$(mktemp -t matia-pdf-dec).pdf"
    mutool clean -d "$pdf" "$dec" >/dev/null 2>&1 || { rm -f "$dec"; dec=""; }
    [ -s "$dec" ] || { rm -f "$dec"; dec=""; }
  elif command -v qpdf >/dev/null 2>&1; then
    dec="$(mktemp -t matia-pdf-dec).pdf"
    qpdf --qdf --object-streams=disable "$pdf" "$dec" >/dev/null 2>&1 || { rm -f "$dec"; dec=""; }
    [ -s "$dec" ] || { rm -f "$dec"; dec=""; }
  fi
  # 字形码有**两种宽度**，都表示"一个字形一个码"，不能只认一种：
  #   Type3 路径：`<XX>`   （1 字节码 = 仓内码，ADR-0017 之前的产物）
  #   Type0 路径：`<XXXX>` （2 字节码 = CID，ADR-0017 之后的默认产物）
  # 只认 `<XX>` 会让 Type0 产物数出 0 个字形 → 这条断言在**正确的产物上**报红。
  n=$(grep -a -o '\[[^]]*\] TJ' "${dec:-$pdf}" 2>/dev/null \
        | grep -a -o -E '<([0-9A-Fa-f]{2}|[0-9A-Fa-f]{4})>' | wc -l | tr -d ' ')
  [ -n "$dec" ] && rm -f "$dec"
  printf '%s' "${n:-0}"
}
GLYPHS="$(pdf_glyphs "$PDF")"
[[ "$GLYPHS" =~ ^[0-9]+$ ]] || fail "字形数提取失败（拿到：'$GLYPHS'）"
[ "$GLYPHS" -gt 0 ] || fail "内容流里找不到任何字形（内容流可能被压缩且无 mutool/qpdf；不猜数字，直接失败）"

# 文本层（pdftotext）：字节数（任务口径 >1000）、字符数、每页是否非空
TXT="$(mktemp -t matia-pdf-text)"
pdftotext "$PDF" "$TXT" 2>/dev/null || { rm -f "$TXT"; fail "pdftotext 提取失败（PDF 打不开？）"; }
TEXT_BYTES="$(wc -c < "$TXT" | tr -d ' ')"
TEXT_CHARS="$(tr -d '\f' < "$TXT" | wc -m | tr -d ' ')"
# 每页是否有文本层：按 pdftotext 的换页符 \f 切分统计（100 页也只提取一次，不逐页再调 pdftotext）
EMPTY_PAGES="$(awk -v n="$PAGES" 'BEGIN{RS="\f"} NR<=n { s=$0; gsub(/[[:space:]]/,"",s); if (length(s)==0) printf "%s ", NR }' "$TXT" | sed 's/ *$//')"

# 文本层保真（诊断用）：源文去空白字符的多重集有多少比例能从 PDF 文本层取回。
# 这个数同时暴露「Code 空间够不够」——详见断言后的 WARN。
FIDELITY=""
DISTINCT_SRC=""
COVERED=""
CHARS_UTF8=""
PY_OUT=""
if command -v python3 >/dev/null 2>&1; then
  PY_OUT="$(python3 - "$IN" "$TXT" 2>/dev/null <<'PYEOF'
import sys, collections
src_path, txt_path = sys.argv[1], sys.argv[2]
raw = open(src_path, encoding='utf-8', errors='replace').read()
blocks = []
for para in raw.split("\n\n"):
    t = para.strip()
    if not t:
        continue
    blocks.append(t[2:].strip() if t.startswith("# ") else t.replace("\n", " "))
src = [c for c in "".join(blocks) if not c.isspace()]
raw_pdf = open(txt_path, encoding='utf-8', errors='replace').read()
pdf = [c for c in raw_pdf if not c.isspace()]
cs, cp = collections.Counter(src), collections.Counter(pdf)
hit = sum(min(n, cp[c]) for c, n in cs.items())
recall = (hit * 100.0 / len(src)) if src else 0.0
covered = sum(1 for c in cs if cp[c] > 0)
# 字符数按 UTF-8 计（wc -m 在 C locale 下会退化成字节数）
print(f"{recall:.1f} {len(cs)} {covered} {len(raw_pdf.replace(chr(12), ''))}")
PYEOF
)"
  if [ -n "$PY_OUT" ]; then
    read -r FIDELITY DISTINCT_SRC COVERED CHARS_UTF8 <<< "$PY_OUT"
    [ -n "$CHARS_UTF8" ] && TEXT_CHARS="$CHARS_UTF8"
  else
    echo "  NOTE: 文本层保真诊断脚本执行失败 → 跳过诊断（不影响三项硬断言）"
  fi
else
  echo "  NOTE: 无 python3 → 跳过文本层保真诊断（不影响三项硬断言）"
fi

rm -f "$TXT"

# 文本层保真：**序列比对**（不是"有多少字形可提取"，那个指标永远 100%）
python3 - "$PDF" "$IN" <<'PYEOF' || FIDELITY_OK=0
import sys, subprocess, difflib
pdf, src_path = sys.argv[1], sys.argv[2]
txt = subprocess.run(["pdftotext","-enc","UTF-8",pdf,"-"],capture_output=True,text=True).stdout
src = open(src_path, encoding="utf-8").read()
def norm(s):
    s = s.replace("\f", "")          # 换页符：不剥会让整体错位
    return "".join(ch for ch in s if not ch.isspace() and ch != "#")
a, b = norm(src), norm(txt)
m = difflib.SequenceMatcher(None, a, b)
same = sum(bl.size for bl in m.get_matching_blocks())
rate = same * 100.0 / max(len(a), 1)
print(f"  保真   {rate:.2f}%  ({same}/{len(a)} 字符按序列匹配)")
sys.exit(0 if rate >= 99.9 else 1)
PYEOF
FIDELITY_OK=$?

# ---------- 三项硬断言 ----------
echo "== 机器侧断言（数字全部从 $PDF 复算）=="
ok_all=1
if [ "$PAGES" -ge "$MIN_PAGES" ]; then
  printf '  页数   %-8s ≥ %-8s OK\n' "$PAGES" "$MIN_PAGES"
else
  printf '  页数   %-8s ≥ %-8s FAIL\n' "$PAGES" "$MIN_PAGES"; ok_all=0
fi
if [ "$GLYPHS" -ge "$MIN_GLYPHS" ]; then
  printf '  字形数 %-8s ≥ %-8s OK\n' "$GLYPHS" "$MIN_GLYPHS"
else
  printf '  字形数 %-8s ≥ %-8s FAIL\n' "$GLYPHS" "$MIN_GLYPHS"; ok_all=0
fi
if [ "$TEXT_BYTES" -gt "$MIN_TEXT_BYTES" ] && [ -z "$EMPTY_PAGES" ]; then
  printf '  文本层 %-8s > %-8s OK（%s 字符，%s 页全非空）\n' "$TEXT_BYTES" "$MIN_TEXT_BYTES" "$TEXT_CHARS" "$PAGES"
else
  [ "$TEXT_BYTES" -gt "$MIN_TEXT_BYTES" ] || { printf '  文本层 %-8s > %-8s FAIL（文本层过短）\n' "$TEXT_BYTES" "$MIN_TEXT_BYTES"; ok_all=0; }
  [ -z "$EMPTY_PAGES" ] || { printf '  文本层          FAIL（这些页没有文本层：%s）\n' "$EMPTY_PAGES"; ok_all=0; }
fi

# ---------- 文本层保真：默认只告警，STRICT_TEXT=1 时升级为硬断言 ----------
if [ -n "$FIDELITY" ]; then
  if [ "${FIDELITY%.*}" -ge 99 ]; then
    printf '  保真   %s%% OK（%s/%s 个不同字形可提取）\n' "$FIDELITY" "$COVERED" "$DISTINCT_SRC"
  elif [ "${STRICT_TEXT:-0}" = "1" ]; then
    printf '  保真   %s%% < 99%% FAIL（%s/%s 个不同字形可提取）\n' "$FIDELITY" "$COVERED" "$DISTINCT_SRC"
    ok_all=0
  else
    printf '  保真   %s%% WARN（%s/%s 个不同字形可提取）\n' "$FIDELITY" "$COVERED" "$DISTINCT_SRC"
    echo "  WARN: 文本层可提取但**串字**：Type3 单字节码空间只有 256 格（crates/matia-core/src/render/pdf_text.rs intern），"
    echo "        样张不同字形 $DISTINCT_SRC 个 > 255 → 码位回绕覆写，只有前 $COVERED 个字形能按 Unicode 正确取出。"
    echo "        影响：搜索/复制会取到错字；S1 的「pdftotext 非空」仍成立。修好后用 STRICT_TEXT=1 把它变成硬断言。"
  fi
fi

if [ "$ok_all" = 1 ]; then
  TEXT_FLAG="文本层 OK"
  [ -n "$FIDELITY" ] && [ "${FIDELITY%.*}" -lt 99 ] && TEXT_FLAG="文本层 OK（保真 ${FIDELITY}%，见 WARN）"
  echo "S1 样张：$PAGES 页 / $GLYPHS 字形 / $TEXT_FLAG"
  echo "产物：$OUT/"
  ls -1 "$OUT" | sed 's/^/  /'
  exit 0
else
  echo "S1 样张断言失败（页数下限 $MIN_PAGES / 字形数下限 ${MIN_GLYPHS} / 文本层下限 ${MIN_TEXT_BYTES}），产物留在 $OUT/ 供排查" >&2
  exit 1
fi
