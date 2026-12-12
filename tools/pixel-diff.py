#!/usr/bin/env python3
"""像素差异（G7 第二层 / 〔ED21〕第三层）——两条正交判据：几何（硬）+ 视觉（软）。

## 为什么改（I2 实测，见 docs/adr/0018-pixel-diff-two-criteria.md）

旧版只有一条判据：逐像素 `|Δ| > 2` 的占比 ≤ 0.1%。这条阈值的**隐含前提**是
「两张图走同一条栅格化路径」——同一个光栅化器 + 同一种字体类型。

PDF 从 Type3（路径填充）换成 Type0/Identity-H（真字体）后：

    逐字形位置差 = 0，pdftotext 逐字节相同      ← 几何完全一致
    300dpi 逐像素差 6.67% / 7.29% / 6.74%      ← 旧判据判红
    3px 高斯模糊后 |Δ|>32 的占比 = 0.0000%（最大差 30/255）

差的是**栅格化路径**（路径填充 vs 字体 hinting + 亚像素定位），不是版式。
所以旧阈值不是「太严」，是**判错了对象**：拿一个总量阈值同时管两件不同的事。
把 0.1% 放宽到 7% 等于删掉这一层门；正确做法是按「差的是什么」拆开计分。

## 两条判据（任一条红 → exit 1）

1. **几何判据（硬、紧）**：两张图的**墨迹包围盒**四端点（左/右/上/下）差
   均 ≤ `--geom-tol`（默认 1px）。整体平移、换行位置错、字落到别的行，
   一定先在这里露出来——这条不看灰度，只看形状落在哪。

2. **视觉判据（软、宽）**：先把两张图各做 3px 高斯模糊（`--blur-sigma 3`
   `--blur-radius 9`，即 σ=3px、截断 3σ），**再**统计 `|Δ| > --pix-tol`
   （默认 32/255）的像素占比 ≤ `--vis-ratio`（默认 0.05%）。

   为什么要模糊：抗锯齿边缘差 1 个灰阶人眼看不见，但在逐像素统计里是噪声；
   模糊把这种高频抖动摊平，模糊后还超阈值的才是真的版式错位（人眼也看得见）。

   「软」= 阈值宽，**不是「只告警」**：超了就是红（负控制用例 D 靠它判红）。

## 为什么这两条不会退化成「永远绿」

`tools/fixtures/pixel-diff-negative.sh` 是硬约束，6 组控制每次 CI 都跑（比对之前）：

| 用例 | 造什么 | 期望 | 谁抓 |
|---|---|---|---|
| A | 两张完全相同的图（2 页） | 绿 | — |
| B | 整幅平移 3px | **红** | 几何（包围盒端点 Δ=3 > 1） |
| C | 墨色 0 → 30（模拟 hinting 色差） | **绿** | 谁都不该抓（30 < 32） |
| D | 中间一行垂直移动 5px | **红** | **视觉**（几何看不见行内错位） |
| E | 墨色 0 → 40（C 的边界对照） | **红** | 视觉（40 > 32） |
| F | 页边 1px 细线右移 2px | **红** | **几何**（视觉看不见：面积太小，模糊后只剩 14） |

B 红 / C 绿是这一对判据的关键分辨力：**平移要红，色差要绿**。
D 与 F 互为镜像，是"两条判据真正交"的实测证据：
D 是 geom=OK / vis=FAIL（视觉独有），F 是 geom=FAIL / vis=OK（几何独有）。
E 证明 32/255 这条线有真边界，不是橡皮图章。

## 用法

    python3 tools/pixel-diff.py <dir_a> <dir_b> [选项]
    python3 tools/pixel-diff.py a/page-1.pgm b/page-1.pgm [选项]   # 单文件也支持

    --geom-tol   1        几何：包围盒端点允许差（px）
    --vis-ratio  0.0005   视觉：超阈像素占比上限（0.05%）
    --pix-tol    32       视觉：灰度差阈值（0..255）
    --blur-sigma  3       视觉：高斯 σ（"3px 模糊"= σ 3px；见下）
    --blur-radius 9       视觉：核截断半径（默认 3σ，19 taps）
    --ink-max    250      墨迹定义：灰度 < 此值算墨（pdftoppm -gray 白底=255）
    --no-fast-path        强制真算模糊（默认在原始最大差 ≤ --pix-tol 时跳过，结果等价）
    --json                机器可读输出（一行 JSON）

退出码：0 两条判据都过 / 1 有页不过 / 2 用法或输入错误。
"""

import argparse
import glob
import json
import math
import os
import sys
from operator import mul

SHIFT = 12                      # 定点权重的小数位：卷积用整数，避免浮点不确定
SCALE = 1 << SHIFT


# ---------------------------------------------------------------- PGM 读入

def read_pgm(path):
    """读 P5 二进制 PGM → (w, h, bytes)。不用第三方库，CI 里 pdftoppm 直接产。"""
    with open(path, "rb") as f:
        data = f.read()
    n = len(data)
    idx = 0
    fields = []
    while len(fields) < 4:
        while idx < n and data[idx:idx + 1].isspace():
            idx += 1
        if idx >= n:
            raise ValueError(f"{path}: 头部截断（只读到 {len(fields)} 个字段）")
        if data[idx:idx + 1] == b"#":
            while idx < n and data[idx:idx + 1] not in (b"\n", b"\r"):
                idx += 1
            continue
        start = idx
        while idx < n and not data[idx:idx + 1].isspace():
            idx += 1
        fields.append(data[start:idx])
    idx += 1                                    # 跳过 maxval 后的那一个空白
    magic = fields[0]
    if magic != b"P5":
        raise ValueError(f"{path}: 只支持 P5 二进制 PGM（收到 {magic!r}）")
    w, h, maxv = int(fields[1]), int(fields[2]), int(fields[3])
    if w <= 0 or h <= 0:
        raise ValueError(f"{path}: 尺寸非法 {w}x{h}")
    if maxv <= 0 or maxv > 65535:
        raise ValueError(f"{path}: maxval 非法 {maxv}")
    px = data[idx:idx + w * h]
    if len(px) < w * h:
        raise ValueError(f"{path}: 像素数据不足（要 {w*h} 字节，只有 {len(px)}）")
    if maxv != 255:                             # 归一化到 0..255（pdftoppm 恒为 255）
        px = bytes((v * 255 + maxv // 2) // maxv for v in px)
    return w, h, px


# ---------------------------------------------------------------- 判据一：几何

def ink_bbox(px, w, h, ink_max):
    """墨迹包围盒 → (left, right, top, bottom)；整幅纯白返回 None。

    只认「灰度 < ink_max」为墨：pdftoppm -gray 的白底是 255，抗锯齿边缘是中间灰。
    端点取像素下标（含），所以两幅同尺寸图的端点差可以直接和 px 比较。
    """
    top = None
    bottom = -1
    left = w
    right = -1
    for y in range(h):
        base = y * w
        row = px[base:base + w]
        if min(row) >= ink_max:                 # C 级快筛：整行无墨
            continue
        if top is None:
            top = y
        bottom = y
        lo = 0
        while row[lo] >= ink_max:
            lo += 1
        hi = w - 1
        while row[hi] >= ink_max:
            hi -= 1
        if lo < left:
            left = lo
        if hi > right:
            right = hi
    if top is None:
        return None
    return (left, right, top, bottom)


def geom_verdict(bbox_a, bbox_b, tol):
    """四端点差都 ≤ tol 才算过。返回 (ok, deltas 或 None)。"""
    if bbox_a is None or bbox_b is None:
        # 一边有墨一边没有 = 最严重的不一致（整页空白 / 整页糊了）
        return (bbox_a is None and bbox_b is None), None
    deltas = tuple(abs(p - q) for p, q in zip(bbox_a, bbox_b))
    return max(deltas) <= tol, deltas


# ---------------------------------------------------------------- 判据二：视觉

def gauss_kernel(sigma, radius):
    """归一化高斯核（定点整数）。权重和强制等于 SCALE——
    否则整幅图会系统性变亮/变暗，制造本不存在的差异。"""
    if sigma <= 0:
        raise ValueError("--blur-sigma 必须 > 0")
    raw = [math.exp(-0.5 * (i / sigma) ** 2) for i in range(-radius, radius + 1)]
    s = sum(raw)
    k = [max(0, int(round(x / s * SCALE))) for x in raw]
    k[radius] += SCALE - sum(k)
    return k


def blur(px, w, h, k, r):
    """可分离高斯：横一遍 + 纵一遍。边界夹取（复制最近像素），
    等价于在白边上做零梯度延拓——不会在页面边缘造出假的黑边。"""
    taps = 2 * r + 1
    tmp = bytearray(w * h)
    for y in range(h):
        base = y * w
        row = px[base:base + w]
        pad = bytes((row[0],)) * r + row + bytes((row[-1],)) * r
        view = memoryview(pad)
        for x in range(w):
            tmp[base + x] = sum(map(mul, view[x:x + taps], k)) >> SHIFT
    out = bytearray(w * h)
    for y in range(h):
        base = y * w
        for x in range(w):
            acc = 0
            for j in range(taps):
                yy = y + j - r
                if yy < 0:
                    yy = 0
                elif yy >= h:
                    yy = h - 1
                acc += tmp[yy * w + x] * k[j]
            out[base + x] = acc >> SHIFT
    return out


def vis_verdict(px_a, px_b, w, h, k, r, pix_tol, fast=True):
    """返回 (ratio, raw_max, blur_max)。

    快速路径（默认开）：模糊是凸组合，|blur(a)-blur(b)| ≤ max|a-b|，
    所以「原始最大差 ≤ pix_tol」⇒ 模糊后不可能有像素超阈 ⇒ ratio 必为 0。
    这是**等价加速**（不是放宽）：I2 那种最大差 30 的页直接跳过 3px 卷积。
    """
    raw_max = 0
    for x, y in zip(px_a, px_b):
        d = x - y
        if d < 0:
            d = -d
        if d > raw_max:
            raw_max = d
    if fast and raw_max <= pix_tol:
        return 0.0, raw_max, raw_max
    ba = blur(px_a, w, h, k, r)
    bb = blur(px_b, w, h, k, r)
    over = 0
    blur_max = 0
    for x, y in zip(ba, bb):
        d = x - y
        if d < 0:
            d = -d
        if d > blur_max:
            blur_max = d
        if d > pix_tol:
            over += 1
    return over / float(w * h), raw_max, blur_max


# ---------------------------------------------------------------- 配对 / 主流程

def collect(arg):
    """目录 → 里面所有 .pgm（按名排序）；单文件 → 就它自己。"""
    if os.path.isdir(arg):
        return [(os.path.basename(p), p)
                for p in sorted(glob.glob(os.path.join(arg, "*.pgm")))]
    if os.path.isfile(arg):
        return [(os.path.basename(arg), arg)]
    return None


def pair_pages(fa, fb):
    """优先同名配对（a/page-1.pgm ↔ b/page-1.pgm）；名字对不上才按顺序配。"""
    names_a = [n for n, _ in fa]
    names_b = [n for n, _ in fb]
    if names_a == names_b:
        return list(zip(fa, fb)), True
    if len(fa) == len(fb):
        return list(zip(fa, fb)), False
    return None, False


def main(argv=None):
    ap = argparse.ArgumentParser(
        prog="pixel-diff.py",
        description="像素差异：几何判据（墨迹包围盒，硬）+ 视觉判据（模糊后差分，软）",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog=(
            "示例：\n"
            "  python3 tools/pixel-diff.py out/b1 baselines/desktop/b1\n"
            "  python3 tools/pixel-diff.py out/i2/page-1.pgm out/f2/page-1.pgm --json\n"
            "\n"
            "判据一（几何，硬）：墨迹包围盒左/右/上/下端点差 ≤ --geom-tol（默认 1px）\n"
            "判据二（视觉，软）：3px 高斯模糊后 |Δ|>--pix-tol 的占比 ≤ --vis-ratio（默认 0.05%）\n"
            "任一条红 → exit 1。口径与理由见 docs/dev/visual-baseline.md\n"
        ),
    )
    ap.add_argument("dir_a", metavar="A", help="目录（比里面所有 .pgm）或单个 .pgm")
    ap.add_argument("dir_b", metavar="B", help="目录或单个 .pgm")
    ap.add_argument("--geom-tol", type=int, default=1,
                    help="几何判据：包围盒端点允许差 px（默认 1）")
    ap.add_argument("--vis-ratio", type=float, default=0.0005,
                    help="视觉判据：超阈像素占比上限（默认 0.0005 = 0.05%%）")
    ap.add_argument("--pix-tol", type=int, default=32,
                    help="视觉判据：模糊后灰度差阈值 0..255（默认 32）")
    ap.add_argument("--blur-sigma", type=float, default=None,
                    help="视觉判据：高斯 σ（默认 3.0 —— 「3px 高斯模糊」按 σ=3px 读）")
    ap.add_argument("--blur-radius", type=int, default=None,
                    help="视觉判据：核截断半径 px（默认 3σ；σ=3 时 9 → 19 taps）")
    ap.add_argument("--ink-max", type=int, default=250,
                    help="墨迹定义：灰度 < 此值算墨（默认 250，白底=255）")
    ap.add_argument("--no-fast-path", action="store_true",
                    help="禁用等价加速（原始最大差 ≤ pix-tol 时跳过卷积）")
    ap.add_argument("--json", action="store_true", help="输出一行 JSON")
    ap.add_argument("--threshold", type=float, default=None,
                    help="【已废弃】旧参数，等价于 --vis-ratio（几何判据仍生效）")
    args = ap.parse_args(argv)

    if args.threshold is not None:
        print(f"WARN: --threshold 已废弃（旧口径「逐像素差占比」不复存在）；"
              f"按 --vis-ratio {args.threshold} 处理，几何判据仍照常执行。"
              f"新口径见 docs/dev/visual-baseline.md", file=sys.stderr)
        args.vis_ratio = args.threshold
    if args.blur_sigma is None:
        args.blur_sigma = 3.0                    # 「3px 高斯模糊」= σ 3px（见模块文档）
    if args.blur_radius is None:
        args.blur_radius = max(1, int(round(3 * args.blur_sigma)))
    if args.blur_radius < 1:
        ap.error("--blur-radius 必须 ≥ 1")
    if not (0 <= args.pix_tol <= 255):
        ap.error("--pix-tol 必须在 0..255")
    if args.vis_ratio < 0 or args.vis_ratio > 1:
        ap.error("--vis-ratio 必须在 0..1（占比）")

    fa = collect(args.dir_a)
    fb = collect(args.dir_b)
    if fa is None:
        print(f"FAIL: A 不存在或不是文件/目录：{args.dir_a}", file=sys.stderr)
        return 2
    if fb is None:
        print(f"FAIL: B 不存在或不是文件/目录：{args.dir_b}", file=sys.stderr)
        return 2
    if not fa or not fb:
        print(f"FAIL: 目录里没有 .pgm（a={len(fa)} b={len(fb)}）"
              f"——先用 pdftoppm -gray 栅格化", file=sys.stderr)
        return 2

    pairs, same_names = pair_pages(fa, fb)
    if pairs is None:
        print(f"FAIL: 页数不同 a={len(fa)} b={len(fb)}", file=sys.stderr)
        return 1

    k = gauss_kernel(args.blur_sigma, args.blur_radius)

    if not args.json:
        print(f"== pixel-diff ==")
        print(f"  A = {args.dir_a}")
        print(f"  B = {args.dir_b}")
        print(f"  判据一 几何（硬）：墨迹包围盒 左/右/上/下 端点差 ≤ {args.geom_tol}px")
        print(f"  判据二 视觉（软）：高斯模糊 σ={args.blur_sigma:g}px 截断±{args.blur_radius}px 后 "
              f"|Δ|>{args.pix_tol} 的占比 ≤ {args.vis_ratio:.4%}")
        if not same_names:
            print(f"  NOTE: 两边页名不一致，按排序顺序配对（{len(pairs)} 对）")

    pages = []
    n_geom_fail = 0
    n_vis_fail = 0
    worst_vis = 0.0
    worst_geom = 0
    rc = 0

    for (name_a, pa_path), (name_b, pb_path) in pairs:
        label = name_a if name_a == name_b else f"{name_a}~{name_b}"
        try:
            wa, ha, px_a = read_pgm(pa_path)
            wb, hb, px_b = read_pgm(pb_path)
        except (OSError, ValueError) as e:
            print(f"  ❌ {label}: 读图失败：{e}", file=sys.stderr)
            rc = 2
            continue
        if (wa, ha) != (wb, hb):
            # 尺寸不同 = 连坐标都对不上，两条判据一起红
            print(f"  ❌ {label}: 尺寸不同 {wa}x{ha} vs {wb}x{hb}", file=sys.stderr)
            pages.append({"page": label, "geom": "FAIL", "vis": "FAIL",
                          "error": f"dimension mismatch {wa}x{ha} vs {wb}x{hb}"})
            n_geom_fail += 1
            n_vis_fail += 1
            rc = 1
            continue

        bbox_a = ink_bbox(px_a, wa, ha, args.ink_max)
        bbox_b = ink_bbox(px_b, wb, hb, args.ink_max)
        geom_ok, deltas = geom_verdict(bbox_a, bbox_b, args.geom_tol)
        ratio, raw_max, blur_max = vis_verdict(
            px_a, px_b, wa, ha, k, args.blur_radius, args.pix_tol,
            fast=not args.no_fast_path)
        vis_ok = ratio <= args.vis_ratio

        worst_vis = max(worst_vis, ratio)
        if deltas is not None:
            worst_geom = max(worst_geom, max(deltas))
        if not geom_ok:
            n_geom_fail += 1
            rc = 1
        if not vis_ok:
            n_vis_fail += 1
            rc = 1

        rec = {
            "page": label,
            "size": [wa, ha],
            "geom": "OK" if geom_ok else "FAIL",
            "bbox_deltas": list(deltas) if deltas is not None else None,
            "bbox_a": list(bbox_a) if bbox_a else None,
            "bbox_b": list(bbox_b) if bbox_b else None,
            "vis": "OK" if vis_ok else "FAIL",
            "vis_ratio": round(ratio, 8),
            "raw_max_diff": raw_max,
            "blurred_max_diff": blur_max,
        }
        pages.append(rec)

        if not args.json:
            if deltas is None:
                d_txt = "一侧无墨" if (bbox_a is None) != (bbox_b is None) else "两侧无墨"
            else:
                d_txt = "/".join(str(d) for d in deltas)
            flag = "  " if (geom_ok and vis_ok) else "❌"
            print(f"  {flag} {label:<18} geom={'OK  ' if geom_ok else 'FAIL'} "
                  f"Δl/r/t/b={d_txt}(≤{args.geom_tol}) "
                  f"vis={'OK  ' if vis_ok else 'FAIL'} "
                  f"超阈={ratio:.4%}(≤{args.vis_ratio:.4%}) "
                  f"模糊后最大Δ={blur_max} 原始最大Δ={raw_max}")

    verdict = "PASS" if (rc == 0) else "FAIL"

    if args.json:
        print(json.dumps({
            "verdict": verdict,
            "a": args.dir_a,
            "b": args.dir_b,
            "pages": pages,
            "criteria": {
                "geom": {"tol_px": args.geom_tol, "failing_pages": n_geom_fail},
                "vis": {"blur_radius": args.blur_radius, "blur_sigma": args.blur_sigma,
                        "pix_tol": args.pix_tol, "ratio_max": args.vis_ratio,
                        "worst_ratio": round(worst_vis, 8),
                        "failing_pages": n_vis_fail},
            },
        }, ensure_ascii=False))
        return rc

    print(f"  几何：{len(pages) - n_geom_fail}/{len(pages)} 页过（最大端点差 {worst_geom}px）  "
          f"视觉：{len(pages) - n_vis_fail}/{len(pages)} 页过（最大超阈占比 {worst_vis:.4%}）")
    if verdict == "PASS":
        print(f"RESULT: PASS  {len(pages)} 页全过")
    else:
        print(f"RESULT: FAIL  {n_geom_fail} 页几何不过 / {n_vis_fail} 页视觉不过")
    return rc


if __name__ == "__main__":
    sys.exit(main())
