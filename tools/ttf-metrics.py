#!/usr/bin/env python3
"""独立实现的 OpenType 度量读取（**不依赖任何第三方库**）。

用途：S1 交叉验证——与 skrifa 的结果对比，证明我们理解的字形度量是对的。
故意不复用 skrifa 的任何逻辑，只用 struct 解表，属于"第二实现"。
"""
import struct, sys

def u16(b, o): return struct.unpack_from(">H", b, o)[0]
def u32(b, o): return struct.unpack_from(">I", b, o)[0]
def i16(b, o): return struct.unpack_from(">h", b, o)[0]

def tables(buf, offset=0):
    if buf[offset:offset+4] == b"ttcf":
        n = u32(buf, offset + 8)
        offset = u32(buf, offset + 12 + 0 * 4)  # 第一个字体
        assert n >= 1
    num = u16(buf, offset + 4)
    out = {}
    for i in range(num):
        rec = offset + 12 + i * 16
        tag = buf[rec:rec+4].decode("latin1")
        out[tag] = (u32(buf, rec+8), u32(buf, rec+12))
    return out, offset

def cmap_lookup(buf, cmap_off, cp):
    n = u16(buf, cmap_off + 2)
    best = None
    for i in range(n):
        pid = u16(buf, cmap_off + 4 + i*8)
        eid = u16(buf, cmap_off + 6 + i*8)
        sub = cmap_off + u32(buf, cmap_off + 8 + i*8)
        fmt = u16(buf, sub)
        if (pid, eid) in ((3,10),(0,4),(0,6)) and fmt == 12:
            best = (12, sub)
        elif (pid, eid) in ((3,1),(0,3)) and fmt == 4 and best is None:
            best = (4, sub)
    if not best:
        raise SystemExit("找不到可用 cmap 子表")
    fmt, sub = best
    if fmt == 4:
        segx2 = u16(buf, sub + 6)
        ends = sub + 14
        starts = ends + segx2 + 2
        deltas = starts + segx2
        ranges = deltas + segx2
        for s in range(segx2 // 2):
            end = u16(buf, ends + s*2)
            if cp > end: continue
            start = u16(buf, starts + s*2)
            if cp < start: return None
            delta = i16(buf, deltas + s*2)
            ro = u16(buf, ranges + s*2)
            if ro == 0:
                return (cp + delta) & 0xFFFF
            gi = ranges + s*2 + ro + (cp - start) * 2
            g = u16(buf, gi) if gi + 2 <= len(buf) else 0
            return None if g == 0 else (g + delta) & 0xFFFF
        return None
    # format 12
    ngroups = u32(buf, sub + 12)
    for g in range(ngroups):
        base = sub + 16 + g * 12
        sc, ec, sg = u32(buf, base), u32(buf, base+4), u32(buf, base+8)
        if sc <= cp <= ec:
            return sg + (cp - sc)
    return None

def advance(buf, hmtx_off, hhea_off, gid):
    nlong = u16(buf, hhea_off + 34)
    if gid < nlong:
        return u16(buf, hmtx_off + gid * 4)
    return u16(buf, hmtx_off + (nlong - 1) * 4)

def main():
    path = sys.argv[1]
    cps = [0x6C38, 0x4E2D, 0x6587, 0x0041, 0x0030, 0xFF0C]
    buf = open(path, "rb").read()
    tabs, off = tables(buf)
    upem = u16(buf, tabs["head"][0] + 18)
    print(f"font: {path}  units_per_em: {upem}")
    for cp in cps:
        gid = cmap_lookup(buf, tabs["cmap"][0], cp)
        if gid is None:
            print(f"  U+{cp:04X} 无字形"); continue
        adv = advance(buf, tabs["hmtx"][0], tabs["hhea"][0], gid)
        milli = round(adv * 1000 * 10 / upem)  # 10pt
        print(f"  U+{cp:04X}  gid={gid:<6} adv_units={adv:<6} @10pt={milli} (1/1000pt)")

if __name__ == "__main__":
    main()
