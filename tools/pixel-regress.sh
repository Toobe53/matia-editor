#!/usr/bin/env bash
# S-03 像素回归测量装置（D-20 裁决：**本机固定基准 + 100dpi 灰度 + 裁到版心**）。
#
# 为什么需要"装置"而不只有判据：
#   `tools/pixel-diff.py` 只定义"怎么比"（几何 ≤1px + 视觉 ≤0.05%，ADR-0020），
#   但没定义"比之前的图从哪来"、哪台机器、什么 DPI、怎么裁。同一份 PDF 在
#   300dpi 与 100dpi 下、裁不裁版心下，结论可以完全不同（S-03 原文）。
#   本脚本把 S-03 缺口补成一条可复跑的命令：
#
#     1) `pdftoppm -gray -r 100`   —— 固定 100dpi、灰度、PGM（pixel-diff 的输入格式）
#     2) 裁到版心                  —— A4 210×297mm，`PageSetup::a4_default()` 的 25mm 边距
#                                      （`crates/matia-core/src/layout.rs`），按 DPI 折算像素
#     3) 调 `tools/pixel-diff.py`  —— 复用它已有的两条判据（不在本脚本里重写阈值）
#
# 用法：
#     bash tools/pixel-regress.sh A.pdf B.pdf
#
# 退出码：0 两 PDF 在固定口径下一致（PASS） / 1 有页不过（FAIL） / 2 前置条件或用法错误。
#   缺 `pdftoppm` 一律 exit 2 并打印安装命令——不静默跳过（跳过 = 假绿）。
#
# 已知边界：
#   - 只支持 **A4 竖版** PDF（本产品当前唯一 A4 模板；非 A4 页面直接报错，不硬裁）。
#   - 本装置是"本机固定基准"，跨机器数字不可比（D-20 与 bench-machine.md 同一条规矩）。
#   - 默认比对**全部页**。像素判据的视觉层要做 3px 高斯模糊（纯 Python），
#     20 页、且真的不一致时会走完整卷积（实测约 1–3 分钟）；只想抽页时用
#     `PIXEL_REGRESS_PAGES=1-3 bash tools/pixel-regress.sh A.pdf B.pdf`。
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

#: D-20：固定 100 dpi 灰度
DPI=100
#: A4 与 25mm 边距（PageSetup::a4_default：210×297mm、margin 25mm、正文 10.5pt）
PAGE_W_MM=210
PAGE_H_MM=297
MARGIN_MM=25

TOOL="tools/pixel-diff.py"
TMP="$(mktemp -d -t matia-pixel-regress)"
trap 'rm -rf "$TMP"' EXIT

# 可选页码范围（pdftoppm -f/-l）：默认全部页。只影响"比哪几页"，不改判据与 DPI。
PPM_RANGE=()
if [ -n "${PIXEL_REGRESS_PAGES:-}" ]; then
  case "$PIXEL_REGRESS_PAGES" in
    *-*)
      PPM_RANGE=(-f "${PIXEL_REGRESS_PAGES%-*}" -l "${PIXEL_REGRESS_PAGES#*-}")
      ;;
    *)
      PPM_RANGE=(-f "$PIXEL_REGRESS_PAGES" -l "$PIXEL_REGRESS_PAGES")
      ;;
  esac
fi

die() { echo "pixel-regress: ❌ $*" >&2; exit 2; }
fail() { echo "pixel-regress: ❌ $*" >&2; exit 1; }

usage() {
  cat >&2 <<'EOF'
用法：bash tools/pixel-regress.sh A.pdf B.pdf

  S-03 像素回归装置：100dpi 灰度栅格化 + 裁到版心（A4，25mm 边距）+ tools/pixel-diff.py
  退出码：0 = 一致（PASS）；1 = 有页不过（FAIL）；2 = 前置条件/用法错误。
EOF
}

[ "$#" -eq 2 ] || { usage; exit 2; }
A="$1"
B="$2"

echo "== pixel-regress（S-03 装置）=="

# ---------- 0) 前置检查：缺任何一项都明确失败，不降级 ----------
for f in "$A" "$B"; do
  [ -f "$f" ] || die "找不到 PDF：$f"
  [ -s "$f" ] || die "PDF 是空文件：$f"
done
[ -f "$TOOL" ] || die "找不到 ${TOOL}（装置依赖它的两条判据，不在本脚本里重写阈值）"
command -v python3 >/dev/null 2>&1 || die "缺 python3"
if ! command -v pdftoppm >/dev/null 2>&1; then
  die "缺 pdftoppm（S-03 的栅格化入口）。安装：brew install poppler（macOS）/
      sudo apt install poppler-utils（Linux）。装好后重跑本命令。"
fi
PPM_VER="$(pdftoppm -v 2>&1 | head -1)"
PY_VER="$(python3 --version 2>&1)"

# ---------- 本机固定基准的机器信息（写进输出：数字必须绑环境） ----------
UNAME_S="$(uname -s)"; UNAME_M="$(uname -m)"
if command -v sw_vers >/dev/null 2>&1; then
  OS_DESC="macOS $(sw_vers -productVersion)"
else
  OS_DESC="$UNAME_S $(uname -r)"
fi
CPU_DESC="$(sysctl -n machdep.cpu.brand_string 2>/dev/null || echo "$UNAME_M")"
NCPU="$(sysctl -n hw.ncpu 2>/dev/null || echo '?')"
HOST="$(hostname -s 2>/dev/null || hostname)"

# 100dpi 下的 A4 页面像素与版心像素（用 mm 精确折算，不写死魔法数字）
read -r PAGE_W_PX PAGE_H_PX MARGIN_PX <<EOF
$(python3 - "$DPI" "$PAGE_W_MM" "$PAGE_H_MM" "$MARGIN_MM" <<'PY'
import math
import sys
dpi, w_mm, h_mm, m_mm = (float(x) for x in sys.argv[1:5])
# 页面像素按 pdftoppm 的取整口径向上取（实测 A4@100dpi = 827×1170），
# 边距按四舍五入到最近像素（25mm@100dpi = 98.425 → 98）。
w = math.ceil(w_mm / 25.4 * dpi - 1e-9)
h = math.ceil(h_mm / 25.4 * dpi - 1e-9)
m = round(m_mm / 25.4 * dpi)
print(w, h, m)
PY
)
EOF

echo "  基准机   : ${HOST}（${OS_DESC} / ${UNAME_M} / ${CPU_DESC} / ${NCPU} 核）"
echo "  基准口径 : 本机固定基准（D-20）；跨机器数字不可比"
echo "  栅格化   : pdftoppm -gray -r ${DPI}（${PPM_VER}）"
echo "  裁剪     : A4 ${PAGE_W_MM}×${PAGE_H_MM}mm，PageSetup::a4_default() 边距 ${MARGIN_MM}mm"
echo "             → 版心 $((PAGE_W_MM - 2 * MARGIN_MM))×$((PAGE_H_MM - 2 * MARGIN_MM))mm；@${DPI}dpi 边距≈${MARGIN_PX}px"
echo "             → 保留像素 x∈[${MARGIN_PX}, $((PAGE_W_PX - MARGIN_PX))) y∈[${MARGIN_PX}, $((PAGE_H_PX - MARGIN_PX)))"
echo "  A        : $A"
echo "  B        : $B"
echo "  判据     : 复用 ${TOOL}（几何 ≤1px + 视觉 σ=3px 模糊后 >32/255 占比 ≤0.05%，ADR-0020）"
echo "  工具链   : ${PY_VER}"
if [ "${#PPM_RANGE[@]}" -gt 0 ]; then
  echo "  页范围   : PIXEL_REGRESS_PAGES=${PIXEL_REGRESS_PAGES}（只比这几页；判据不变）"
else
  echo "  页范围   : 全部页（PIXEL_REGRESS_PAGES 可只抽几页）"
fi
echo

# ---------- 1) 栅格化（100dpi 灰度 PGM） ----------
rasterize() { # rasterize <pdf> <outdir>
  local pdf="$1" outdir="$2"
  mkdir -p "$outdir"
  # bash 3.2（macOS 自带）在 set -u 下展开空数组会报 unbound，用 ${a[@]+...} 惯用法
  if ! pdftoppm -gray -r "$DPI" ${PPM_RANGE[@]+"${PPM_RANGE[@]}"} "$pdf" "$outdir/page" \
      2>"$outdir/pdftoppm.err"; then
    echo "pixel-regress: ❌ pdftoppm 栅格化失败：$pdf" >&2
    sed 's/^/    /' "$outdir/pdftoppm.err" >&2 || true
    echo "  （PDF 打不开？先跑 pdfinfo \"$pdf\" 看看）" >&2
    exit 1
  fi
  ls "$outdir"/page-*.pgm >/dev/null 2>&1 || {
    echo "pixel-regress: ❌ pdftoppm 没产出任何 PGM：$pdf" >&2
    exit 1
  }
}
echo "== 1) 栅格化 @${DPI}dpi 灰度 =="
rasterize "$A" "$TMP/a"
rasterize "$B" "$TMP/b"

# 页数必须先对齐：pixel-diff 按排序配对，页数不同会静默少比（假绿风险）
NA="$(ls "$TMP/a"/page-*.pgm | wc -l | tr -d ' ')"
NB="$(ls "$TMP/b"/page-*.pgm | wc -l | tr -d ' ')"
echo "  页数：A=${NA} 页 / B=${NB} 页"
[ "$NA" = "$NB" ] || fail "页数不同（A=${NA} / B=${NB}）——按 S-03 口径直接判红，不做部分比对"

# ---------- 2) 裁到版心（python inline：只处理 P5 二进制 PGM，零第三方依赖） ----------
echo
echo "== 2) 裁到版心（按 ${DPI}dpi 折算的 ${MARGIN_PX}px 边距）=="
python3 - "$TMP/a" "$TMP/b" "$PAGE_W_PX" "$PAGE_H_PX" "$MARGIN_PX" <<'PY' || exit 2
import glob
import os
import sys

src_a, src_b, want_w, want_h, margin = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), int(sys.argv[5])


def read_pgm(path):
    with open(path, "rb") as f:
        data = f.read()
    # P5 header：magic / width height / maxval，之后才是像素；header 里允许空白与注释
    idx = 0
    fields = []
    n = len(data)
    while len(fields) < 4:
        while idx < n and data[idx : idx + 1].isspace():
            idx += 1
        if idx >= n:
            raise ValueError("%s: PGM 头部截断" % path)
        if data[idx : idx + 1] == b"#":
            while idx < n and data[idx : idx + 1] not in (b"\n", b"\r"):
                idx += 1
            continue
        start = idx
        while idx < n and not data[idx : idx + 1].isspace():
            idx += 1
        fields.append(data[start:idx])
    idx += 1  # 跳过 maxval 后那一个空白
    if fields[0] != b"P5":
        raise ValueError("%s: 只支持 P5 二进制 PGM（pdftoppm -gray 直出）" % path)
    w, h, maxv = int(fields[1]), int(fields[2]), int(fields[3])
    if maxv != 255:
        raise ValueError("%s: maxval 必须 255（pdftoppm 恒为 255）" % path)
    px = data[idx : idx + w * h]
    if len(px) < w * h:
        raise ValueError("%s: 像素数据不足" % path)
    return w, h, px


def crop_write(src, dst):
    w, h, px = read_pgm(src)
    if abs(w - want_w) > 2 or abs(h - want_h) > 2:
        raise SystemExit(
            "pixel-regress: ❌ %s 是 %dx%d 像素，不是 A4@%ddpi（期望≈%dx%d）。"
            "本装置只支持 A4 竖版（D-20 口径），不硬裁。"
            % (os.path.basename(src), w, h, 100, want_w, want_h)
        )
    x0, x1 = margin, w - margin
    y0, y1 = margin, h - margin
    out = bytearray()
    for y in range(y0, y1):
        row = y * w
        out += px[row + x0 : row + x1]
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    with open(dst, "wb") as f:
        f.write(b"P5\n%d %d\n255\n" % (x1 - x0, y1 - y0))
        f.write(bytes(out))
    return x1 - x0, y1 - y0


for src_dir in (src_a, src_b):
    dst_dir = src_dir + "-crop"
    n = 0
    for p in sorted(glob.glob(os.path.join(src_dir, "page-*.pgm"))):
        cw, ch = crop_write(p, os.path.join(dst_dir, os.path.basename(p)))
        n += 1
    print("  %s：%d 页 → 版心 %dx%d px" % (os.path.basename(src_dir), n, cw, ch))
PY

# ---------- 3) 复用 pixel-diff.py 的两条判据 ----------
echo
echo "== 3) tools/pixel-diff.py（几何 + 视觉，ADR-0020）=="
python3 "$TOOL" "$TMP/a-crop" "$TMP/b-crop"
RC=$?
echo
if [ "$RC" -eq 0 ]; then
  echo "RESULT: PASS（pixel-regress：${NA} 页在 100dpi 灰度 + 版心裁剪口径下一致）"
else
  echo "RESULT: FAIL（pixel-regress：${NA} 页中至少一页不过；口径见上）"
fi
exit "$RC"
