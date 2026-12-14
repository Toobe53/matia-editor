// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! layout 域（排版）——转发 `matia_core::layout` 的既有公开面。
//!
//! 本模块**不包含业务、不改排版算法**：所有类型与函数都直接来自 `matia_core::layout`，
//! 这里只提供统一出口（`kernel-architecture.md` §2.1），供 ABI / CLI / 插件经
//! `matia_kernel::layout` 访问（H6）。经由本模块与直接调用 `matia_core::layout`
//! 的产出逐字节一致。
//!
//! 转发的是**完整公开面**：`PageSetup`、`LayoutResult`、`Page`、`PageItem`、`Block`
//! 等类型，`layout` / `layout_with_options` / `layout_with_resources` /
//! `layout_with_diagnostics` 等入口，以及 `TocReport`、`FurnitureOpts` 等辅助类型。
//! `matia_core::layout` 新增的公开项会随通配再导出自动出现，本模块不另立语义。
pub use matia_core::layout::*;

#[cfg(test)]
mod tests {
    use super::{LayoutResult, PageSetup};

    #[test]
    fn forwards_core_layout_public_surface() {
        // 类型与固有方法都可经 matia_kernel::layout 解析。
        let setup = PageSetup::a4_default();
        assert!(setup.validate().is_ok());
        assert_eq!(
            setup.content_width(),
            setup.width - setup.margin - setup.margin
        );

        let result = LayoutResult {
            setup,
            pages: Vec::new(),
            glyph_count: 0,
        };
        assert_eq!(result.setup, PageSetup::a4_default());
        assert!(result.pages.is_empty());
    }
}
