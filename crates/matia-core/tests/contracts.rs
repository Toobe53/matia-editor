// SPDX-License-Identifier: Apache-2.0
//! **契约测试**（开发文档 §24）。
//!
//! 规则：改以下任一项之前，必须先让对应测试变绿。
//! - 版面参数 → `test_contract_page_setup_fields`
//! - 格式版本 → `test_contract_format_version_range`
//! - 断行语义 → `test_contract_break_semantics`
//! - 坐标转换 → `test_contract_page_point`

use matia_core::doc::{is_readable, Tree, SUPPORTED_FORMAT};
use matia_core::geom::Length;
use matia_core::layout::{page_point, LayoutResult, PageSetup};
use matia_core::line::kp::{break_items, Item};

#[test]
fn test_contract_page_setup_fields() {
    // A4：210×297mm = 595.276×841.890pt；25mm 边距；正文 10.5pt；行距 1.5
    let s = PageSetup::a4_default();
    assert!(
        (s.width.to_pt_f64() - 595.276).abs() < 0.01,
        "A4 宽（210mm，1mm=72/25.4pt）"
    );
    assert!(
        (s.height.to_pt_f64() - 841.89).abs() < 0.01,
        "A4 高（297mm）"
    );
    assert!(
        (s.margin.to_pt_f64() - 70.866).abs() < 0.01,
        "25mm = 70.866pt"
    );
    assert_eq!(s.body_size.0, 10_500, "正文 10.5pt");
    assert_eq!(s.heading_size.0, 18_000, "标题 18pt");
    assert_eq!(s.line_height_permille, 1500, "行距 1.5");

    // 演示版 16:9 = 960×540pt 精确值（不是 mm 近似）
    let d = PageSetup::slide_16x9();
    assert_eq!(d.width.0, 960_000);
    assert_eq!(d.height.0, 540_000);
    assert_eq!(d.body_size.0, 24_000, "演示正文 24pt");

    // T-25 追加字段（ADR-0018 第 5 项 / D-04）：**字段只增不删**，默认值 = 中文默认 kern+liga。
    // 这条断言的作用是钉住"新字段有默认值且默认值是 D-04 的结论"，不是钉住字段名拼写。
    assert_eq!(
        s.shape_features.get("kern"),
        Some(1),
        "D-04：中文默认开 kern"
    );
    assert_eq!(
        s.shape_features.get("liga"),
        Some(1),
        "D-04：中文默认开 liga"
    );
    assert_eq!(
        s.shape_features.get("ss01"),
        None,
        "ss01 会换字形形状，必须由模板显式请求，不许默认开"
    );
    assert_eq!(
        d.shape_features, s.shape_features,
        "A4 与 16:9 两种版式的默认特性必须相同：版式不该改变字形序列（同源多输出）"
    );
}

#[test]
fn test_contract_format_version_range() {
    // 开发文档 §30：可读范围**至少**是 当前-2；D-11（2026-12-13）把当前升到 4。
    //
    // 判据从"当前-2 的滑动窗口"改成闭区间 [MIN_SUPPORTED_FORMAT, SUPPORTED_FORMAT]：
    // 升到 v4 后旧公式会把 v1 一起拒掉，而 v1 的节点行（4 列）与 v2 同形、同一个解析
    // 分支吃得下 —— 那是**能力倒退**，不是契约要求（§30 说的是"至少"）。
    assert_eq!(SUPPORTED_FORMAT, 4, "当前格式版本（D-11：块级属性）");
    assert!(is_readable(4) && is_readable(3) && is_readable(2));
    assert!(is_readable(1), "v1 仍可读：是 当前-2 的**超集**，不是违约");
    assert!(!is_readable(0), "v0 不存在（版本号从 1 起）");
    assert!(!is_readable(5), "未来版本必须拒绝");

    // 版本号不在范围时必须是明确错误（MT-1003），不能静默当最新版处理
    let err = Tree::from_canonical("format_version\t99\n").unwrap_err();
    assert_eq!(err.code.number(), 1003);
}

#[test]
fn test_contract_break_semantics() {
    // KP 契约：Box/Glue/Penalty 三件套；INF_PENALTY 的符号语义；
    // 末行 parfillskip 豁免（行宽足够时整段一行，不因"末行太松"而碎行）
    let mut items = Vec::new();
    for _ in 0..3 {
        items.push(Item::Box {
            width: Length::from_milli(10_000),
        });
        items.push(Item::Glue {
            width: Length::ZERO,
            stretch: Length::from_milli(5_000),
            shrink: Length::ZERO,
        });
    }
    items.push(Item::Penalty {
        width: Length::ZERO,
        cost: -10_000,
        flagged: false,
    });
    // 行宽 100pt：三字 30pt 加可伸胶，应能一行排下（末行豁免）
    let br = break_items(&items, Length::from_pt(100), 3000);
    assert!(!br.is_empty(), "必须能断");
    assert_eq!(br.len(), 1, "三字应排成一行（parfillskip 豁免生效）");
    assert_eq!(br[0].item, items.len() - 1, "唯一断点在文末强制断点");
}

#[test]
fn test_contract_page_point() {
    // 坐标契约：页面坐标 = 边距 + 排版坐标（左上原点、y 向下、pt）
    let res = LayoutResult {
        setup: PageSetup::a4_default(),
        pages: Vec::new(),
        glyph_count: 0,
    };
    let m = res.setup.margin.to_pt_f64();
    let (x0, y0) = page_point(&res, Length::ZERO, Length::ZERO);
    assert!((x0 - m).abs() < 1e-9);
    assert!((y0 - m).abs() < 1e-9);

    let (x1, y1) = page_point(&res, Length::from_pt(12), Length::from_pt(34));
    assert!((x1 - (m + 12.0)).abs() < 1e-9);
    assert!((y1 - (m + 34.0)).abs() < 1e-9);

    // 排版坐标增大 → 页面坐标同向增大（y 向下，不翻转）
    let (_, y2) = page_point(&res, Length::ZERO, Length::from_pt(100));
    assert!(y2 > y1, "y 必须向下增长");
}
