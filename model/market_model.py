#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
LaTeX 新时代客户端 — 市场 / 单位经济模型
=========================================
所有输入参数集中在 PARAMS，改一个数就能重跑。
数据来源标注方式：
  [S] = 官网/官方公报原文可查（已核对，见报告附录）
  [A] = 假设值（给区间，不做点估计）
输出：output/*.csv + output/模型.xlsx

运行：
  <PY> model/market_model.py
"""
from __future__ import annotations

import csv
import json
import os
from dataclasses import dataclass, field, asdict

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "output")
os.makedirs(OUT, exist_ok=True)

# --------------------------------------------------------------------------
# 1. 参数区
# --------------------------------------------------------------------------
PARAMS = {
    # --- 市场基数 (中国) [S] 教育部《2024年全国教育事业发展统计公报》 ---
    "cn_grad_enrolled": 409.54e4,   # 在学研究生 409.54 万人
    "cn_grad_phd_enrolled": 67.63e4,
    "cn_grad_master_enrolled": 341.92e4,
    "cn_grad_graduates_yr": 108.36e4,   # 年毕业研究生
    "cn_undergrad_admit_yr": 489.97e4,  # 年本科招生
    "cn_college_grads_yr": 1222e4,      # 2025 届高校毕业生
    # --- 渗透率假设 [A] ---
    "tex_pen_grad": 0.15,      # 研究生中真正用 LaTeX 的比例（工/理/部分社科）
    "tex_pen_undergrad": 0.03, # 本科生中用 LaTeX 的比例（毕设/竞赛/留学申请）
    "cn_faculty_researcher": 20e4,  # 高校教师+科研院所+期刊+工程文档用户 [A]
    # --- 付费意愿 [A] 价格锚来自 TeXPage ¥18/36/59、LoongTeX ¥23 ---
    "cn_paid_rate": 0.08,      # 活跃 LaTeX 用户中愿意付费的比例
    "cn_arpu_yr": 150.0,       # 人民币/年（¥150 ≈ 每天 0.41 元）
    "global_paid_pool_low": 5.0e5,   # 全球愿意付费的 LaTeX 工具用户（低）
    "global_paid_pool_high": 1.5e6,  # （高）
    "global_arpu_yr_usd": 150.0,
    "usd_cny": 7.1,
    # --- 使用强度 [A] ---
    "compiles_per_month": 24,
    "compile_seconds_avg": 25,
    "vCPU_hour_cny": 0.05,     # 云 Spot vCPU·h
    "compile_farm_padding": 3.0,  # 常驻热池系数
    "storage_gb_per_user": 2.0,
    "storage_cny_gb_month": 0.12,
    "bandwidth_cny_yr": 2.0,
    # --- AI 成本 [A] 三种模型档位 ---
    "ai_calls_yr_light": 300,      # 每次交互
    "ai_in_tok_per_call": 5000,
    "ai_out_tok_per_call": 1000,
    "ai_calls_yr_agent": 1000,     # Agent/MCP 式全项目上下文
    "ai_in_tok_per_call_agent": 30000,
    "ai_out_tok_per_call_agent": 1000,
    "price_cheap_in": 1.0,         # ¥/百万 token（国产廉价）
    "price_cheap_out": 8.0,
    "price_premium_in": 20.0,      # ¥/百万 token（Claude/GPT 级）
    "price_premium_out": 100.0,
    # --- 运营成本 ---
    "pay_channel_pct": 0.01,   # 微信/支付宝
    "pay_store_pct": 0.05,     # Paddle/LemonSqueezy（桌面端绕开 Apple 30%）
    "support_tickets_per_user_yr": 0.15,
    "support_cost_per_ticket": 40.0,
    "support_fte_cny_yr": 150000.0,
    "users_per_support_fte": 10000,
    "fixed_infra_cny_month": 2000.0,
    "update_cdn_cny_yr": 1.0,  # 桌面端更新分发
    # --- 增长 ---
    "free_to_paid": 0.04,      # Overleaf 官方口径：活跃用户付费率 < 5%
    "free_user_cost_cny_yr": 4.0,
    "cac_organic": 15.0,
    "cac_paid": 120.0,
}


# --------------------------------------------------------------------------
# 2. 市场测算
# --------------------------------------------------------------------------
def market_size(p: dict) -> dict:
    grad_tex = p["cn_grad_enrolled"] * p["tex_pen_grad"]
    under_tex = p["cn_undergrad_admit_yr"] * p["tex_pen_undergrad"]
    cn_active = grad_tex + under_tex + p["cn_faculty_researcher"]
    cn_paying = cn_active * p["cn_paid_rate"]
    cn_pool = cn_paying * p["cn_arpu_yr"]

    g_low = p["global_paid_pool_low"] * p["global_arpu_yr_usd"]
    g_high = p["global_paid_pool_high"] * p["global_arpu_yr_usd"]

    return {
        "cn_grad_tex_users": grad_tex,
        "cn_undergrad_tex_users": under_tex,
        "cn_active_latex_users": cn_active,
        "cn_paying_users": cn_paying,
        "cn_serviceable_pool_cny_yr": cn_pool,
        "global_pool_usd_yr_low": g_low,
        "global_pool_usd_yr_high": g_high,
        "global_pool_cny_yr_low": g_low * p["usd_cny"],
        "global_pool_cny_yr_high": g_high * p["usd_cny"],
    }


# --------------------------------------------------------------------------
# 3. 单位经济：三种形态
# --------------------------------------------------------------------------
def unit_econ(p: dict, revenue_cny: float, mode: str) -> dict:
    """mode: cloud_bundled_cheap | cloud_bundled_premium | cloud_byok | desktop_license"""
    compiles_yr = p["compiles_per_month"] * 12
    cpu_hours = (
        compiles_yr * p["compile_seconds_avg"] / 3600.0 * p["compile_farm_padding"]
    )
    c_compile = 0.0 if mode == "desktop_license" else cpu_hours * p["vCPU_hour_cny"]
    c_storage = 0.0 if mode == "desktop_license" else (
        p["storage_gb_per_user"] * p["storage_cny_gb_month"] * 12
    )
    c_bandwidth = p["update_cdn_cny_yr"] if mode == "desktop_license" else p["bandwidth_cny_yr"]

    if mode in ("cloud_bundled_cheap", "cloud_bundled_premium"):
        n, tin, tout = p["ai_calls_yr_agent"], p["ai_in_tok_per_call_agent"], p["ai_out_tok_per_call_agent"]
        pin, pout = (
            (p["price_cheap_in"], p["price_cheap_out"])
            if mode == "cloud_bundled_cheap"
            else (p["price_premium_in"], p["price_premium_out"])
        )
        c_ai = n / 1e6 * tin * pin + n / 1e6 * tout * pout
    else:
        c_ai = 0.0  # BYO-key：用户自带 key，成本转移到用户

    c_pay = revenue_cny * (p["pay_store_pct"] if mode == "desktop_license" else p["pay_channel_pct"])
    c_support = p["support_fte_cny_yr"] / p["users_per_support_fte"]
    c_fixed = p["fixed_infra_cny_month"] * 12 / p["users_per_support_fte"]

    costs = {
        "compile": c_compile, "storage": c_storage, "bandwidth": c_bandwidth,
        "ai": c_ai, "payment": c_pay, "support": c_support, "fixed": c_fixed,
    }
    total = sum(costs.values())
    gross = revenue_cny - total
    return {
        "mode": mode,
        "revenue_cny_yr": revenue_cny,
        **{f"c_{k}": round(v, 2) for k, v in costs.items()},
        "cost_total": round(total, 2),
        "gross_profit": round(gross, 2),
        "gross_margin": round(gross / revenue_cny, 4),
        "ai_share_of_revenue": round(c_ai / revenue_cny, 4),
    }


# --------------------------------------------------------------------------
# 4. 免费层漏斗
# --------------------------------------------------------------------------
def funnel(p: dict, paying_target: int, free_cost: float, arpu: float) -> dict:
    """free_cost=0 即"本地优先/无免费层"模型。"""
    free_users = paying_target / p["free_to_paid"]
    free_burn = free_users * free_cost
    rev = paying_target * arpu
    gm = 0.85
    gp = rev * gm
    fte = max(1, paying_target // p["users_per_support_fte"])
    ebitda = gp - free_burn - p["support_fte_cny_yr"] * fte
    # 获客：CAC 按"免费用户"计，摊到付费用户要除以转化率
    cac_paid_per_payer = p["cac_paid"] / p["free_to_paid"]
    cac_org_per_payer = p["cac_organic"] / p["free_to_paid"]
    return {
        "paying_target": paying_target,
        "required_free_users": round(free_users),
        "free_tier_burn_cny": round(free_burn),
        "revenue_cny": round(rev),
        "gross_profit_cny": round(gp),
        "ebitda_cny": round(ebitda),
        "eff_cac_per_payer_if_paid": round(cac_paid_per_payer),
        "eff_cac_per_payer_if_organic": round(cac_org_per_payer),
        "payback_yrs_if_paid": round(cac_paid_per_payer / (arpu * gm), 1),
        "payback_yrs_if_organic": round(cac_org_per_payer / (arpu * gm), 1),
    }


# --------------------------------------------------------------------------
# 5. 三年情景
# --------------------------------------------------------------------------
SCENARIOS = {
    "悲观": dict(paying=2000, arpu=150, orgs=0, org_price=0),
    "基准": dict(paying=8000, arpu=200, orgs=20, org_price=50000),
    "乐观": dict(paying=30000, arpu=250, orgs=100, org_price=80000),
}


def scenarios() -> list[dict]:
    rows = []
    for name, s in SCENARIOS.items():
        c_rev = s["paying"] * s["arpu"]
        b_rev = s["orgs"] * s["org_price"]
        rows.append({
            "scenario": name,
            "paying_users": s["paying"],
            "arpu_cny": s["arpu"],
            "c_revenue_cny": c_rev,
            "orgs": s["orgs"],
            "b_revenue_cny": b_rev,
            "arr_cny": c_rev + b_rev,
            "arr_cny_wan": round((c_rev + b_rev) / 1e4, 1),
        })
    return rows


# --------------------------------------------------------------------------
# 6. 评分卡
# --------------------------------------------------------------------------
SCORECARD = [
    # (维度, 权重, 现状分, 换定位后分, 依据)
    ("需求真实性", 0.12, 7, 8, "痛点真实：门槛/编译慢/中文模板差；但已被部分满足"),
    ("差异化", 0.16, 3, 7, "现状=Overleaf 已上线的 AI+MCP；换定位=本地优先+多后端+合规"),
    ("付费意愿/ARPU", 0.14, 4, 6, "中国价格锚 ¥18-59/月，免费替代品(Overleaf/VS Code)极强"),
    ("市场规模", 0.14, 3, 7, "LaTeX 细分全球 $1-3 亿/年；无障碍PDF/技术文档合规盘大 10 倍"),
    ("技术可行性", 0.12, 7, 7, "可行；三块硬骨头：沙箱、包版本锁定、AI 成本"),
    ("执行难度/团队", 0.10, 5, 5, "单人 12-18 个月到 v1；关键外包：TeX 分发、字体、CRDT"),
    ("壁垒可建立性", 0.08, 3, 6, "AI 无壁垒；本地引擎+模板+合规规则库可积累"),
    ("渠道/获客", 0.08, 5, 6, "学术社区口碑+模板 SEO+小红书/B站，慢但便宜"),
    ("合规/法务/安全", 0.04, 5, 5, "TeX Live 许可需清理；桌面端恶意 .tex = 本地 RCE"),
    ("时机", 0.02, 6, 7, "Agent 能力刚够用；但对手 2026 已上线"),
]


def score() -> dict:
    w = sum(r[1] for r in SCORECARD)
    now = sum(r[1] * r[2] for r in SCORECARD) / w
    piv = sum(r[1] * r[3] for r in SCORECARD) / w
    return {"weight_sum": w, "score_now": round(now, 2), "score_pivot": round(piv, 2)}


# --------------------------------------------------------------------------
# 7. 主流程
# --------------------------------------------------------------------------
def main() -> None:
    p = PARAMS
    m = market_size(p)
    ue = [
        unit_econ(p, 36 * 12, "cloud_bundled_cheap"),
        unit_econ(p, 36 * 12, "cloud_bundled_premium"),
        unit_econ(p, 36 * 12, "cloud_byok"),
        unit_econ(p, 99, "desktop_license"),
    ]
    fn_cloud = [dict(funnel(p, n, p["free_user_cost_cny_yr"], p["cn_arpu_yr"]), variant="云SaaS+免费层")
                for n in (1000, 5000, 10000, 30000)]
    fn_local = [dict(funnel(p, n, 0.0, 99.0), variant="本地优先+无免费层")
                for n in (1000, 5000, 10000, 30000)]
    fn = fn_cloud + fn_local
    sc = scenarios()
    sco = score()

    def dump(name: str, rows: list[dict]) -> None:
        if not rows:
            return
        path = os.path.join(OUT, f"{name}.csv")
        keys = list(rows[0].keys())
        with open(path, "w", newline="", encoding="utf-8-sig") as fh:
            wr = csv.DictWriter(fh, fieldnames=keys)
            wr.writeheader()
            wr.writerows(rows)
        print(f"  -> {path}")

    print("=" * 66)
    print("A. 市场测算")
    for k, v in m.items():
        print(f"   {k:32s} {v:,.0f}")
    dump("A_market", [m])

    print("=" * 66)
    print("B. 单位经济（每付费用户/年）")
    hdr = ["mode", "revenue_cny_yr", "c_ai", "c_support", "cost_total", "gross_margin", "ai_share_of_revenue"]
    print("   " + " | ".join(f"{h:>14s}" for h in hdr))
    for r in ue:
        print("   " + " | ".join(f"{str(r[h]):>14s}" for h in hdr))
    dump("B_unit_econ", ue)

    print("=" * 66)
    print("C. 漏斗（付费率 4%）")
    for r in fn:
        print("   " + json.dumps(r, ensure_ascii=False))
    dump("C_funnel", fn)

    print("=" * 66)
    print("D. 三年情景")
    for r in sc:
        print("   " + json.dumps(r, ensure_ascii=False))
    dump("D_scenarios", sc)

    print("=" * 66)
    print(f"E. 评分卡  现状={sco['score_now']}/10   换定位={sco['score_pivot']}/10  (权重和={sco['weight_sum']})")
    dump("E_scorecard", [
        {"dimension": d, "weight": w, "score_now": a, "score_pivot": b, "note": n}
        for d, w, a, b, n in SCORECARD
    ])

    # xlsx 汇总
    try:
        import xlsxwriter
        xp = os.path.join(OUT, "模型.xlsx")
        wb = xlsxwriter.Workbook(xp)
        wb.add_worksheet  # noqa
        sheets = {
            "A_市场": [m],
            "B_单位经济": ue,
            "C_漏斗": fn,
            "D_情景": sc,
            "E_评分卡": [
                {"dimension": d, "weight": w, "score_now": a, "score_pivot": b, "note": n}
                for d, w, a, b, n in SCORECARD
            ],
            "F_参数": [{k: v for k, v in PARAMS.items()}],
        }
        for sname, rows in sheets.items():
            ws = wb.add_worksheet(sname[:31])
            keys = list(rows[0].keys())
            ws.write_row(0, 0, keys)
            for i, row in enumerate(rows, start=1):
                for j, k in enumerate(keys):
                    v = row[k]
                    ws.write(i, j, v if not isinstance(v, (list, dict)) else str(v))
            ws.freeze_panes(1, 0)
        wb.close()
        print(f"  -> {xp}")
    except Exception as exc:  # xlsx 可选
        print(f"  (xlsx 跳过: {exc})")


if __name__ == "__main__":
    main()
