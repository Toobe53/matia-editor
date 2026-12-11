#!/usr/bin/env python3
"""像素差异（G7 的第二层）：比较两个目录下的 PGM(P5) 图。

为什么用 PGM 而不是 PNG：PGM 无需任何第三方库即可解析，CI 用
`pdftoppm -gray` 直接产出，避免在测试链上引入图像库依赖。
"""
import sys, os, glob

def read_pgm(path):
    with open(path, "rb") as f:
        data = f.read()
    # P5\n<w> <h>\n<maxval>\n<pixels>
    idx = 0
    fields = []
    while len(fields) < 4:
        while data[idx:idx+1].isspace():
            idx += 1
        if data[idx:idx+1] == b'#':
            while data[idx:idx+1] not in (b'\n', b''):
                idx += 1
            continue
        start = idx
        while not data[idx:idx+1].isspace():
            idx += 1
        fields.append(data[start:idx])
    idx += 1
    magic, w, h, _maxv = fields[0], int(fields[1]), int(fields[2]), int(fields[3])
    if magic != b'P5':
        raise ValueError(f"{path}: 只支持 P5 PGM（收到 {magic!r}）")
    return w, h, data[idx:idx + w * h]

def main():
    if len(sys.argv) < 3:
        print("用法: pixel-diff.py <dir_a> <dir_b> [阈值，默认 0.001]")
        return 2
    a, b = sys.argv[1], sys.argv[2]
    thr = float(sys.argv[3]) if len(sys.argv) > 3 else 0.001
    fa = sorted(glob.glob(os.path.join(a, "*.pgm")))
    fb = sorted(glob.glob(os.path.join(b, "*.pgm")))
    if not fa or not fb:
        print(f"FAIL: 目录里没有 .pgm（a={len(fa)} b={len(fb)}）")
        return 2
    if len(fa) != len(fb):
        print(f"FAIL: 页数不同 a={len(fa)} b={len(fb)}")
        return 1
    worst = 0.0
    bad = 0
    for pa, pb in zip(fa, fb):
        wa, ha, da = read_pgm(pa)
        wb, hb, db = read_pgm(pb)
        if (wa, ha) != (wb, hb):
            print(f"  ❌ 尺寸不同 {os.path.basename(pa)}: {(wa,ha)} vs {(wb,hb)}")
            bad += 1
            continue
        diff = sum(1 for x, y in zip(da, db) if abs(x - y) > 2)
        ratio = diff / float(wa * ha)
        worst = max(worst, ratio)
        if ratio > thr:
            print(f"  ❌ {os.path.basename(pa)} 差异 {ratio:.4%} > {thr:.2%}")
            bad += 1
    print(f"比较 {len(fa)} 页，超阈值 {bad} 页，最大差异 {worst:.4%}")
    return 1 if bad else 0

if __name__ == "__main__":
    sys.exit(main())
