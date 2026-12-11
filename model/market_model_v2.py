#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
Matia / LaTeX新时代 — 市场与单位经济模型 v2（2026-12 数据刷新版）
=================================================================
用途：把"人人都能用"这句定位，换成能算的四个数：TAM / SAM / SOM / 盈亏平衡点。
标注：[S] = 官方/一手可查数据（来源写在 SRC）；[A] = 假设值，只给区间不给点估计。

运行： python3 model/market_model_v2.py
输出： model/output_v2/*.csv + 终端表
"""
from __future__ import annotations
import csv
import os
from dataclasses import dataclass

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "output_v2")
os.makedirs(OUT, exist_ok=True)

SRC = {
    "moe2024": "教育部《2024年全国教育事业发展统计公报》2025-06-11",
    "book2024": "北京开卷 2024 图书零售市场（码洋 1129 亿元，教辅 +18.73%）",
    "overleaf": "GetLatka 2025-07 估算 Overleaf ARR $9.1M；Digital Science B2C 中 Overleaf 占约 90% 收入",
    "typst": "Typst 官网定价 Pro $7.99/月；Typst Universe 400+ 包 / 390 模板（2025-08）",
    "ctan": "CTAN 2024-12-31：LaTeX 包 6681 个（在 CTAN 6597）；2026-04 对比 LaTeX 6904 / Typst 634",
    "wps": "金山办公 2025 年报：营收 59.29 亿元，个人业务 36.26 亿元，年度付费个人用户 4615 万",
    "gamma": "Gamma：ARR 破 $1 亿、估值 $21 亿、约 50 人、100M 用户（TNW 2026-08；HBS case）",
    "cnprice": "国内价格锚：Typora 买断 ¥89；思源笔记 ¥148/年；淘宝 LaTeX 代排版 ¥10–300/篇",
    "mkt": "JetBrains Marketplace 抽成 15%；Shopify App Store 首个 $100 万 0%、其后 15%",
    "eaa": "欧盟 EAA 2025-06 生效 + PDF/UA(ISO 14289) 推动可访问文档需求",
}

# ---------------------------------------------------------------- 参数区
P = {
    # 中国基数 [S]
    "cn_grad_enrolled": 409.54e4,
    "cn_grad_graduates_yr": 108.36e4,     # 年毕业研究生
    "cn_teacher_all": 1885.10e4,          # 专任教师总数
    "cn_teacher_hs": 230.18e4,            # 普通高中专任教师
    "cn_teacher_voc": 72.94e4,            # 中职专任教师
    "cn_teacher_he": 205.0e4,             # [A] 高校专任教师（量级）
    # 机构侧 [A]
    "cn_publishers": 580,                 # 出版社数量（量级）
    "cn_publishers_buy_rate": 0.05,
    "inst_price_low": 8000.0,
    "inst_price_high": 30000.0,
    # 企业侧 [A]
    "cn_bid_firms": 5.0e4,                # 常年投标/写技术文档的企业
    "cn_bid_buy_rate": 0.01,
    "biz_price": 3000.0,
    # 转化假设 [A]
    "grad_need_perfect_fmt": 0.60,
    "grad_pay_rate": 0.08,
    "teacher_do_handout": 0.30,
    "teacher_pay_rate": 0.05,
    # 价格 [S]+[A]
    "price_cn_lifetime": 199.0,           # 国内个人买断（对齐 ¥89–¥148 锚）
    "price_cn_year": 128.0,
    "price_global_year_usd": 99.0,
    "usd_cny": 7.10,
    # 成本 [A]
    "cac_cn_cny": 60.0,                   # 个人用户获客成本（内容/投放混合）
    "cac_global_usd": 25.0,
    "infra_per_user_yr_cny": 8.0,         # 本地优先架构 -> 极低
    "support_per_user_yr_cny": 12.0,
    "solo_opportunity_cost_cny": 300_000.0,  # 个人开发者年薪机会成本
    "store_cut": 0.30,                    # 应用商店分成
    # 扩展包（自营 SKU vs 商城）[A]
    "pack_price": 99.0,
    "pack_attach_rate": 0.15,             # 买主产品的用户里买包的比例
    "mkt_share": 0.30,                    # 若做商城，我方抽成
}

TAM_LABEL = "所有人（你说的人人）"
# 全球同赛道对照 [S]
GLOBAL_AR = {
    "Overleaf（在线 LaTeX，30M 用户）": (9.1, 30.0),      # 百万美元 ARR 区间
    "Typst（新一代排版，公司化）": (2.0, 12.0),           # 未公开，量级估计
    "Gamma（AI 演示/文档）": (100.0, 120.0),
}


def seg(label, pool, rate, pay, arpu, note=""):
    return {
        "赛道": label,
        "池子(人/家)": pool,
        "触达率[A]": rate,
        "付费率[A]": pay,
        "ARPU(元/年)": arpu,
        "年度可及收入(元)": pool * rate * pay * arpu,
        "备注": note,
    }


def build_sam():
    rows = []
    # 学生/研究者
    rows.append(seg("研究生毕业论文格式合规", P["cn_grad_graduates_yr"],
                    P["grad_need_perfect_fmt"], P["grad_pay_rate"],
                    P["price_cn_lifetime"] / 3, "3年摊销买断价"))
    # 教师
    t_pool = P["cn_teacher_hs"] + P["cn_teacher_voc"] + P["cn_teacher_he"]
    rows.append(seg("中学/中职/高校教师做讲义", t_pool,
                    P["teacher_do_handout"], P["teacher_pay_rate"],
                    P["price_cn_lifetime"] / 2, "教师更看一次性买断"))
    # 教辅/出版机构
    rows.append(seg("出版社/教辅机构（机构授权）", P["cn_publishers"],
                    P["cn_publishers_buy_rate"], 1.0,
                    (P["inst_price_low"] + P["inst_price_high"]) / 2, "按席位/年"))
    # 企业标书
    rows.append(seg("投标/技术文档企业", P["cn_bid_firms"],
                    P["cn_bid_buy_rate"], 1.0, P["biz_price"], "按年订阅"))
    return rows


def scenario(name, sam_capture, global_users, pack_attach_mult, years=3):
    """个人开发者在第 N 年的可交付收入（净到手，已扣商店分成）。"""
    sam = sum(r["年度可及收入(元)"] for r in build_sam())
    cn_rev = sam * sam_capture
    gl_rev = global_users * P["price_global_year_usd"] * P["usd_cny"] * (1 - P["store_cut"])
    pack_rev = (cn_rev / P["price_cn_year"]) * P["pack_attach_rate"] * pack_attach_mult * P["pack_price"]
    gross = cn_rev + gl_rev + pack_rev
    cost = (cn_rev / P["price_cn_year"]) * (P["infra_per_user_yr_cny"] + P["support_per_user_yr_cny"]) \
        + global_users * 2.0 * P["usd_cny"] \
        + P["solo_opportunity_cost_cny"] * 1.0
    return {
        "情景": name,
        "国内捕获率": sam_capture,
        "海外付费用户": global_users,
        "国内收入": round(cn_rev),
        "海外收入": round(gl_rev),
        "扩展包收入": round(pack_rev),
        "总营收": round(gross),
        "成本": round(cost),
        "净利": round(gross - cost),
        "个人年收入(税前后)": round(gross - cost + P["solo_opportunity_cost_cny"]),
    }


def break_even_users():
    """覆盖机会成本的国内付费用户数（只算国内、¥128/年）。"""
    net_per_user = P["price_cn_year"] - P["infra_per_user_yr_cny"] - P["support_per_user_yr_cny"] - P["cac_cn_cny"]
    return P["solo_opportunity_cost_cny"] / net_per_user, net_per_user


def marketplace_sensitivity():
    rows = []
    for users in (2000, 5000, 10000, 20000, 50000):
        for packs in (1, 2, 3):
            sales = users * P["pack_attach_rate"] * packs
            rev = sales * P["pack_price"] * P["mkt_share"]
            rows.append({"付费用户": users, "人均买包数": packs,
                         "包销量": round(sales), "我方抽成收入": round(rev)})
    return rows


def main():
    sam_rows = build_sam()
    sam_total = sum(r["年度可及收入(元)"] for r in sam_rows)

    with open(os.path.join(OUT, "A_sam.csv"), "w", newline="", encoding="utf-8-sig") as f:
        w = csv.DictWriter(f, fieldnames=list(sam_rows[0].keys()))
        w.writeheader()
        w.writerows(sam_rows)
        w.writerow({"赛道": "合计SAM", "池子(人/家)": "", "触达率[A]": "", "付费率[A]": "",
                    "ARPU(元/年)": "", "年度可及收入(元)": round(sam_total), "备注": "国内"})

    scen = [
        scenario("保守（只做论文+讲义，无海外）", 0.05, 200, 0.5),
        scenario("基准（两滩头+海外Pro）", 0.15, 2000, 1.0),
        scenario("乐观（加上机构/教辅）", 0.35, 8000, 1.5),
    ]
    with open(os.path.join(OUT, "B_scenarios.csv"), "w", newline="", encoding="utf-8-sig") as f:
        w = csv.DictWriter(f, fieldnames=list(scen[0].keys()))
        w.writeheader()
        w.writerows(scen)

    be_users, net_per = break_even_users()
    mkt = marketplace_sensitivity()

    print("=" * 78)
    print("一、国内 SAM（真能收到钱的那一层，不是 TAM）")
    print("=" * 78)
    for r in sam_rows:
        print(f"  {r['赛道']:<26} 池子 {r['池子(人/家)']:>12,.0f}  → ¥{r['年度可及收入(元)']:>12,.0f}/年")
    print(f"  {'合计':<26} {'':>12}     ¥{sam_total:>12,.0f}/年 ≈ {sam_total/1e8:.2f} 亿元")
    print(f"  TAM 口号'{TAM_LABEL}'不可算：Word/WPS/Canva/在线文档全部计入，与中国\n"
          f"  个人软件付费习惯冲突（WPS ARPU 仅 ¥78.6/年，4615 万付费用户）。")
    print()

    print("=" * 78)
    print("二、全球同赛道天花板（这是最硬的天花板证据）")
    print("=" * 78)
    for k, (lo, hi) in GLOBAL_AR.items():
        print(f"  {k:<32} ARR 约 ${lo:.0f}M – ${hi:.0f}M")
    print("  结论：全球'在线排版'品类的头部 = 一家千万美元级公司。你复制的是这个品类。")
    print()

    print("=" * 78)
    print("三、个人开发者三情景（第 3 年，净到手）")
    print("=" * 78)
    for s in scen:
        print(f"  {s['情景']:<26} 营收 ¥{s['总营收']:>10,.0f}  净利 ¥{s['净利']:>10,.0f}  "
              f"（机会成本 ¥{P['solo_opportunity_cost_cny']:,.0f}）")
    print()

    print("=" * 78)
    print("四、盈亏平衡点（覆盖机会成本）")
    print("=" * 78)
    print(f"  每位国内付费用户净贡献 ¥{net_per:.0f}/年 → 需要 {be_users:,.0f} 名年付用户")
    print(f"  （¥{P['price_cn_year']:.0f} − 基础设施 ¥{P['infra_per_user_yr_cny']:.0f} − "
          f"支持 ¥{P['support_per_user_yr_cny']:.0f} − 获客 ¥{P['cac_cn_cny']:.0f}）")
    print()

    print("=" * 78)
    print("五、扩展包商城敏感性（抽成 %.0f%%，包价 ¥%.0f，附加率 %.0f%%）" %
          (P["mkt_share"] * 100, P["pack_price"], P["pack_attach_rate"] * 100))
    print("=" * 78)
    print(f"  {'付费用户':>10} {'人均买包':>8} {'包销量':>10} {'我方抽成(元/年)':>16}")
    for r in mkt:
        print(f"  {r['付费用户']:>10,} {r['人均买包数']:>8} {r['包销量']:>10,} {r['我方抽成收入']:>16,}")
    print()
    print("  读法：商城在 1 万付费用户以下时，抽成收入 < 一份打工工资。")
    print("  → 个人阶段：扩展包做成'自营 SKU'，不做'商城'。")

    with open(os.path.join(OUT, "C_breakeven.csv"), "w", newline="", encoding="utf-8-sig") as f:
        w = csv.writer(f)
        w.writerow(["指标", "值"])
        w.writerow(["国内SAM(元/年)", round(sam_total)])
        w.writerow(["单用户年净贡献(元)", round(net_per)])
        w.writerow(["盈亏平衡付费用户数", round(be_users)])
        for k, (lo, hi) in GLOBAL_AR.items():
            w.writerow([f"全球对照 {k} ARR低值(百万美元)", lo])
            w.writerow([f"全球对照 {k} ARR高值(百万美元)", hi])
    with open(os.path.join(OUT, "D_marketplace.csv"), "w", newline="", encoding="utf-8-sig") as f:
        w = csv.DictWriter(f, fieldnames=list(mkt[0].keys()))
        w.writeheader()
        w.writerows(mkt)

    print(f"\nCSV → {OUT}")
    print("数据来源：")
    for k, v in SRC.items():
        print(f"  [{k}] {v}")


if __name__ == "__main__":
    main()
