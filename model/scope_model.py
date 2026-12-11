#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
第三版评估：工程规模模型 + 扩展包市场模型 + 教师市场测算
=========================================================
用途：把"这条路要做多少年"和"扩展包能不能当主业"变成可核算的数字。
运行：<PY> model/scope_model.py
"""
from __future__ import annotations

import os

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "output")
os.makedirs(OUT, exist_ok=True)

# --------------------------------------------------------------------------
# 1. 工程规模：模块 → 人年（保守区间，依据见报告 §2）
# --------------------------------------------------------------------------
MODULES = [
    # (模块, 低, 高, 判断依据, 建议)
    ("自研增量排版引擎（WYSIWYG 下稳定分页/浮动体/跨页脚注）", 25, 40,
     "Typst 用 5 年 + 400 贡献者才做到毫秒级增量；TeX 用 40 年做到批处理完美", "CUT"),
    ("新简化语言 + 与任意 LaTeX 宏包的双向语义映射", 10, 25,
     "TeX 有 ~6000 个宏包；双向映射在上界不可判定，长期维护无底", "CUT"),
    ("LaTeX 包兼容层（覆盖 90% 实际用量的子集）", 6, 12,
     "TeC 宏包语义差异是无穷尽的工单来源", "CUT"),
    ("WYSIWYG 编辑器（含 undo/redo、增量重排、协作就绪）", 15, 20,
     "ProseMirror/Lexical 打了 8 年底层，你还要再叠加排版约束", "CUT"),
    ("视觉 TikZ 绘图工具（形状/路径/贝塞尔/样式面板/源码同步）", 8, 12,
     "DominikPeters/tikz-editor、gtikz 已存在；打磨+分发是机会", "KEEP"),
    ("手写笔矢量输入（笔压/倾斜/平滑/贝塞尔拟合/矢量导出）", 3, 6,
     "Nebo/Concepts 有先例；但把笔迹变成可编辑矢量+出版级输出仍空白", "KEEP"),
    ("手写 → 结构化图形识别（sketch → TikZ/SVG 树）", 3, 6,
     "Sketch2TikZ (arXiv 2611.27620) 已证明可行，但未产品化", "KEEP"),
    ("插件系统 + 审核流水线 + 代码签名 + 沙箱权限模型", 5, 8,
     "Obsidian 花了 3 年 + 大量安全事件；这是公司规模的运维", "CUT"),
    ("多平台（Win/macOS/Linux/iOS/iPadOS/Android/Web）", 8, 12,
     "每加一个平台 ≈ 1 人年 + 永久维护；排版一致性会翻倍", "CUT→1-2 平台"),
    ("AI/MCP 层（9 个结构化工具 + 上下文裁剪 + BYO-Key）", 2, 3,
     "MCP SDK 成熟，工作量主要在上下文裁剪和 AST patch", "KEEP"),
    ("现代 PDF（PDF 2.0 / PDF-UA / 签名 / 表单）", 2, 4,
     "TeX Live 2026 已给 PDF-UA；签名/表单走 qpdf/pyHanko 后处理", "KEEP(审计)"),
    ("合规规则库 + 审计报告 + 机构后台", 3, 5,
     "规则库是脏活，也是唯一能积累的资产", "KEEP"),
]

PY_COST_LOW = 600_000   # 人年综合成本（中国，含社保/设备/管理），元
PY_COST_HIGH = 800_000


def scope() -> dict:
    total_low = sum(m[1] for m in MODULES)
    total_high = sum(m[2] for m in MODULES)
    keep_low = sum(m[1] for m in MODULES if m[4].startswith("KEEP"))
    keep_high = sum(m[2] for m in MODULES if m[4].startswith("KEEP"))
    cut_low = total_low - keep_low
    cut_high = total_high - keep_high
    return {
        "modules": MODULES,
        "full_low_py": total_low, "full_high_py": total_high,
        "full_cost_low": total_low * PY_COST_LOW, "full_cost_high": total_high * PY_COST_HIGH,
        "keep_low_py": keep_low, "keep_high_py": keep_high,
        "keep_cost_low": keep_low * PY_COST_LOW, "keep_cost_high": keep_high * PY_COST_HIGH,
        "cut_low_py": cut_low, "cut_high_py": cut_high,
        "solo_years_low": total_low, "solo_years_high": total_high,
    }


# --------------------------------------------------------------------------
# 2. 扩展包市场模型：要多少用户才能靠"卖扩展包"养公司
# --------------------------------------------------------------------------
def marketplace(target_rev_cny: float, pack_price: float, take_rate: float,
                buy_rate: float) -> dict:
    """target_rev_cny: 你想获得的年收入；pack_price: 扩展包单价；
    take_rate: 平台抽成；buy_rate: 用户中每年买一个扩展包的比例"""
    net_per_purchase = pack_price * take_rate
    purchases_needed = target_rev_cny / net_per_purchase
    users_needed = purchases_needed / buy_rate
    return {
        "target_rev": target_rev_cny,
        "pack_price": pack_price,
        "take_rate": take_rate,
        "net_per_purchase": round(net_per_purchase, 1),
        "purchases_needed": round(purchases_needed),
        "buy_rate": buy_rate,
        "users_needed": round(users_needed),
    }


# --------------------------------------------------------------------------
# 3. 教师/教育市场（"人人"真正落地的人群）
# --------------------------------------------------------------------------
EDU = {
    "专任教师总数": 18_851_000,      # 教育部 2024 公报 [S]
    "各级各类在校生": 286_465_000,   # 同上 [S]
    "高校数": 3_119,
    "本科招生": 4_899_700,
    "研究生在学": 4_095_400,
    "研究生年招生": 1_356_800,
}


def edu_market() -> list[dict]:
    rows = []
    # (人群, 基数, 需要"做数学/科学图形"的比例, 付费率, 年费)
    cases = [
        ("数学/物理/化学/地理/生物 中学教师", 6_000_000, 0.30, 0.05, 199),
        ("高校教师（需出讲义/教材图）", 2_000_000, 0.25, 0.04, 299),
        ("在读研究生（论文插图）", 4_095_400, 0.40, 0.06, 149),
        ("教辅/教材出版编辑", 200_000, 0.50, 0.10, 2_000),
    ]
    for name, base, need, pay, arpu in cases:
        reach = base * need
        paying = reach * pay
        rows.append({
            "人群": name, "基数": round(base), "需图形比例": need,
            "可触达": round(reach), "付费率": pay, "付费用户": round(paying),
            "年费": arpu, "年收入池": round(paying * arpu),
        })
    return rows


# --------------------------------------------------------------------------
# 4. 已有扩展包成功案例换算
# --------------------------------------------------------------------------
BENCHMARKS = [
    ("Brevilabs / Copilot for Obsidian（免费插件 → 订阅）", 19_541, "USD/月",
     "1.7M 用户/3 年；证明「一个免费插件可以做到 ~$20K MRR」"),
    ("Shopify 应用生态（2025 年付给开发者）", 1_300_000_000, "USD/年",
     "需要 200 万+ 有真实营收的商家；是唯一规模化了的插件经济"),
    ("Obsidian 官方立场", 0, "—",
     "官方明确：Community 不是商店，不提供任何内建支付"),
    ("VS Code Marketplace", 0, "—",
     "扩展全部免费，微软不抽成、不提供付费通道"),
]


def main() -> None:
    s = scope()
    print("=" * 74)
    print("A. 工程规模（按你完整描述做完）")
    print(f"   总人年         : {s['full_low_py']} ~ {s['full_high_py']} 人年")
    print(f"   总成本         : ¥{s['full_cost_low']/1e4:,.0f} 万 ~ ¥{s['full_cost_high']/1e4:,.0f} 万")
    print(f"   单人完成       : {s['solo_years_low']} ~ {s['solo_years_high']} 年（单人）")
    print(f"   砍到 KEEP 集合 : {s['keep_low_py']} ~ {s['keep_high_py']} 人年 "
          f"(¥{s['keep_cost_low']/1e4:,.0f}万 ~ ¥{s['keep_cost_high']/1e4:,.0f}万)")
    print(f"   被砍掉的部分   : {s['cut_low_py']} ~ {s['cut_high_py']} 人年")
    print()
    print(f"   {'模块':<52}{'人年':>10}  {'建议':<12}")
    for name, lo, hi, basis, verdict in s["modules"]:
        print(f"   {name[:52]:<52}{lo:>4}–{hi:<5}  {verdict:<12}")
    print()

    print("=" * 74)
    print("B. 扩展包市场：要多少用户才能靠它当主业")
    print(f"   {'目标年收入':>12} {'包单价':>8} {'抽成':>6} {'购买率':>7} {'需成交':>10} {'需活跃用户':>12}")
    for target in (1_000_000, 5_000_000, 10_000_000, 50_000_000):
        for price, take, buy in ((99, 0.30, 0.10), (299, 0.30, 0.08), (999, 0.30, 0.05)):
            m = marketplace(target, price, take, buy)
            print(f"   ¥{target/1e4:>10,.0f}万 {price:>8} {take:>6.0%} {buy:>7.0%} "
                  f"{m['purchases_needed']:>10,} {m['users_needed']:>12,}")
    print()

    print("=" * 74)
    print("C. 教育市场（「人人」能落地的具体人群）")
    rows = edu_market()
    tot = 0
    for r in rows:
        tot += r["年收入池"]
        print(f"   {r['人群']:<30} 基数{r['基数']:>10,} 可触达{r['可触达']:>9,} "
              f"付费{r['付费用户']:>8,}  ¥{r['年收入池']/1e4:>7,.0f}万")
    print(f"   {'合计年收入池':<30}{'':>10}{'':>10}{'':>11}  ¥{tot/1e4:>7,.0f}万")
    print()

    print("=" * 74)
    print("D. 扩展包经济标杆")
    for name, val, unit, note in BENCHMARKS:
        print(f"   {name}")
        print(f"      {val:,} {unit}   —— {note}")
    usd = 7.1
    print(f"   → 换算：Brevilabs ≈ ¥{19_541*usd*12/1e4:,.0f} 万/年（10 人以内团队可养活）")

    # 落盘
    with open(os.path.join(OUT, "F_scope_modules.csv"), "w", encoding="utf-8-sig", newline="") as f:
        import csv
        w = csv.writer(f)
        w.writerow(["模块", "人年低", "人年高", "依据", "建议"])
        for row in MODULES:
            w.writerow(row)
    with open(os.path.join(OUT, "G_edu_market.csv"), "w", encoding="utf-8-sig", newline="") as f:
        import csv
        w = csv.DictWriter(f, fieldnames=list(rows[0].keys()))
        w.writeheader()
        w.writerows(rows)
    with open(os.path.join(OUT, "H_marketplace.csv"), "w", encoding="utf-8-sig", newline="") as f:
        import csv
        w = csv.writer(f)
        w.writerow(["目标年收入", "包单价", "抽成", "购买率", "需成交量", "需活跃用户"])
        for target in (1_000_000, 5_000_000, 10_000_000, 50_000_000):
            for price, take, buy in ((99, 0.30, 0.10), (299, 0.30, 0.08), (999, 0.30, 0.05)):
                m = marketplace(target, price, take, buy)
                w.writerow([target, price, take, buy, m["purchases_needed"], m["users_needed"]])
    print(f"\n   -> {OUT}/F_scope_modules.csv  G_edu_market.csv  H_marketplace.csv")





# ==========================================================================
# 5. 个人开发者产能模型（第五版追加）
# ==========================================================================
SOLO = {
    "名义人月_年": 12.0,
    "运维支持占比": 0.25,      # 发版/工单/文档/发票/法务
    "学习与返工占比": 0.15,    # 不熟的领域（PencilKit、pdfium、约束求解）
    "AI 编码提效": 1.6,        # 2026 年 Claude/Copilot 级别，对"有明确规格"的任务
    "AI 提效适用范围": 0.6,    # 只有 60% 的工作类型受益
}


def solo_capacity() -> dict:
    nominal = SOLO["名义人月_年"]
    after_overhead = nominal * (1 - SOLO["运维支持占比"] - SOLO["学习与返工占比"])
    boost = 1 + (SOLO["AI 编码提效"] - 1) * SOLO["AI 提效适用范围"]
    effective = after_overhead * boost
    return {
        "名义人月/年": nominal,
        "扣运维与学习后": round(after_overhead, 1),
        "AI 加持后有效人月/年": round(effective, 1),
        "档A_3到6人月_需月数": (round(3 / effective * 12), round(6 / effective * 12)),
        "档B_21到36人月_需年数": (round(21 / effective, 1), round(36 / effective, 1)),
        "档C_90到153人月_需年数": (round(90 / effective, 1), round(153 / effective, 1)),
    }


# 12 个月（≈10-14 有效人月）能买到什么：按模块切片的"可交付件"菜单
MENU_12M = [
    ("Figure IR core（几何/约束/序列化）", 2.5, "可做完"),
    ("视觉画布（20 形状 + 贝塞尔 + 连接器 + 样式）", 3.5, "可做完"),
    ("TikZ 单向生成器 + 干净输出", 1.0, "可做完"),
    ("SVG/PDF 导出（dvisvgm / resvg）", 0.8, "可做完"),
    ("VS Code 扩展壳", 0.5, "可做完"),
    ("Obsidian 插件壳", 0.5, "可做完"),
    ("MCP Server（capability schema + 9 工具）", 1.0, "可做完"),
    ("模板库 ×10（学科垂直）", 1.5, "可做完"),
    ("PDF/UA 审计 CLI（复用 veraPDF）", 0.8, "可做完"),
    ("iPad 手写端（PencilKit + 笔压矢量）", 5.0, "做不完（超出一年预算）"),
    ("解析任意 TikZ", 8.0, "永远不要"),
    ("自研排版引擎", 30.0, "永远不要"),
]


def print_solo() -> None:
    s = solo_capacity()
    print("=" * 74)
    print("E. 个人开发者产能（1 人）")
    for k, v in s.items():
        print(f"   {k:28s} {v}")
    print()
    print(f"   {'12 个月内可交付件（≈%s 有效人月预算）' % s['AI 加持后有效人月/年']}")
    print(f"   {'模块':<46}{'人月':>6}  判定")
    tot = 0.0
    for name, pm, verdict in MENU_12M:
        tot += pm
        print(f"   {name[:46]:<46}{pm:>6}  {verdict}")
    print(f"   {'合计':<46}{tot:>6}")


if __name__ == "__main__":
    main()
    print_solo()
