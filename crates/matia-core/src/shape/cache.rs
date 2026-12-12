// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! shaping 结果缓存（T-24，接线见 `docs/dev/editing-layer-spec.md` §5.5）。
//!
//! # 缓存单位是"块文本"，不是"行"
//!
//! pass 1 的流程是"整块 tokenize → 断行"（`layout/build.rs::build_one`），
//! 而 shaping 的输出（字形 id / advance / offset / 簇）**只取决于**
//! `(字体, 字号, 特性, 文本)`，与版心宽无关。所以命中点放在
//! `line::tokenize_items_shaped` 前后：命中时直接拿回这份块文本的
//! `(Item, Token)` 序列，**断行照跑**（`content_width` 不在键里，见 §5.5 的
//! 接线约束 1——`PageSetup` 变了只是多跑断行，不会命中错）。
//!
//! 反过来，如果键里混进"行"或"可用宽"，改字号/边距就会整片失效，
//! 而这两者在编辑时会变（页面设置面板），缓存的意义就没了。
//!
//! # 键
//!
//! 采用 `engine-capability-spec.md:726`–`733` 的 [`ShapeKey`] 六字段。
//! 本模块是**块级**缓存，块内可能混排多个 script/direction run，所以
//! `script`/`dir` 两字段取"混合"哨兵值 0：键里已经含 `run_hash`（整块文本
//! 的字节哈希），script/direction 是由文本**确定性**派生出来的，不会出现
//! "同一个文本键、两个不同 script"的歧义（`shape::script::split_runs` 是纯函数）。
//!
//! # 失效与上限
//!
//! - 换字体：`font_hash` 变 → 整个缓存由 [`crate::edit::layout_cache::LayoutCache`]
//!   重建（本结构不提供"按字体失效"的逐项接口，也没有"清空缓存"的公开接口——
//!   `engine-capability-spec.md:1339`–`1341` 已裁定插件不许清缓存）；
//! - 内存上限 **32 MiB**（PRD §23.1 的字形图集预算同级），**按字形数 LRU**
//!   （同 `:734`）：淘汰时优先丢"最久没被命中"的条目，直到估算占用回到上限内；
//! - 单条就超过上限的块**不缓存**（缓存一个就爆预算，不如直接重算）。
//!
//! 估算口径：`Item` 是 `Copy` 枚举、`Token` 40 字节（`line/mod.rs::Token` 的体积
//! 说明），两者都**没有堆分配**，所以一条的占用 = `items.len() * size_of::<Item>()`
//! `+ tokens.len() * size_of::<Token>()`，再计入键与表项开销。
//!
//! # 纪律
//!
//! 本文件在 `shape/` 下，**不出现 f32/f64**（G2b R1 的扫描根含 `shape`，ADR-0002）。
//! 所有哈希都是 FNV-1a 64：无依赖、确定性、跨进程可复现（STD-T02）。

use std::collections::HashMap;

use crate::geom::Length;
use crate::line::kp::Item;
use crate::line::Token;
use crate::shape::features::ShapeFeatures;
use crate::shape::Shaper;

/// 缓存内存上限：32 MiB（§5.5 接线约束 3）。
pub(crate) const MAX_BYTES: usize = 32 * 1024 * 1024;

/// 混合脚本/方向的哨兵值（块级缓存的 key 里 `script`/`dir` 两字段的取值）。
///
/// 块内可能混排多语言；`run_hash` 已唯一确定文本，而脚本切分是文本的纯函数，
/// 所以这里不需要（也不该）存"某一个 run 的 script"。
const MIXED_SCRIPT: u16 = 0;
/// 混合方向的哨兵值（见 [`MIXED_SCRIPT`]）。
const MIXED_DIRECTION: u8 = 0;

/// shaping 缓存的键（`engine-capability-spec.md:726`–`733` 的六字段）。
///
/// `features` 是 `u64` 位图而不是 `Vec<String>`：哈希顺序稳定、可 `Copy`、可 `Eq`
/// （STD-T02 的确定性要求）。`run_hash` 是**整块文本字节**的 FNV-1a 64。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ShapeKey {
    /// 字体字节哈希（换字体 = 全失效）
    pub(crate) font_hash: u64,
    /// 字号（`Length.milli()`，定点整数，不用 f32）
    pub(crate) size_milli: i32,
    /// ISO 15924 书写系统（块级缓存取混合哨兵，见模块文档）
    pub(crate) script: u16,
    /// 方向（块级缓存取混合哨兵，见模块文档）
    pub(crate) dir: u8,
    /// OpenType 特性位图（由 [`ShapeFeatures`] 的 tag/值表压缩成 64 位）
    pub(crate) features: u64,
    /// 块文本字节哈希（不用 `&str` 做键：省内存、可跨进程）
    pub(crate) run_hash: u64,
}

impl ShapeKey {
    /// 由块文本 + 字号 + 特性 + 字体哈希构造键。
    fn new(font_hash: u64, size_milli: i32, features: &ShapeFeatures, text: &str) -> Self {
        Self {
            font_hash,
            size_milli,
            script: MIXED_SCRIPT,
            dir: MIXED_DIRECTION,
            features: features_bits(features),
            run_hash: fnv1a64(text.as_bytes()),
        }
    }
}

/// FNV-1a 64：确定性、无依赖的字节哈希（STD-T02：不许用 `DefaultHasher` 之类
/// 实现细节会变的东西当缓存键）。
pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// 特性集合 → 64 位值：对**有序**的 `(tag, 值)` 表做 FNV。
///
/// 用有序表而不是哈希集合：`ShapeFeatures` 的遍历序由 tag 字节序唯一决定，
/// 所以同一集合永远得到同一个值；集合等价则值等价。
fn features_bits(features: &ShapeFeatures) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (tag, value) in features.entries() {
        for &b in tag.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h ^= u64::from(value);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// 缓存的负载：一块文本的 tokenize 产物。
///
/// 命中时**克隆**给调用方：这份数据不能被调用方改坏（`build_one` 会回填
/// `Token::gid`、断行会读 `Item` 的宽度），克隆是最省心的隔离方式，代价是
/// 每块每次重排一次 `Vec` 拷贝（远小于重新整形）。
#[derive(Debug, Clone)]
struct Payload {
    items: Vec<Item>,
    tokens: Vec<Token>,
}

/// 一条缓存项 + LRU 记账。
#[derive(Debug, Clone)]
struct Entry {
    payload: Payload,
    /// 最近一次命中/写入的逻辑时钟
    tick: u64,
    /// 估算字节数
    bytes: usize,
}

/// 按"字形数"计价的 LRU shaping 缓存。
///
/// 上层（[`crate::edit::layout_cache::LayoutCache`]）在**会话级**持有一份：
/// 首次全量排版后所有块的 tokenize 结果都在里面，之后改一个字只重排一块，
/// 未变块的 tokenize 直接命中。
///
/// **不提供"清空缓存"接口**（见模块文档的失效规则）。
#[derive(Debug)]
pub(crate) struct ShapeCache {
    /// 字体字节哈希（键的一部分；换字体时上层重建整个缓存）
    font_hash: u64,
    entries: HashMap<ShapeKey, Entry>,
    /// 估算总占用
    bytes: usize,
    /// 逻辑时钟：每次命中/写入 +1，淘汰时取最小者
    tick: u64,
}

impl ShapeCache {
    /// 空缓存。`font_hash` 由上层对字体字节做 FNV 得到（换字体时整份重建）。
    pub(crate) fn new(font_hash: u64) -> Self {
        Self {
            font_hash,
            entries: HashMap::new(),
            bytes: 0,
            tick: 0,
        }
    }

    /// 本缓存的字体哈希（供上层校验"还是不是同一份字体"）。
    pub(crate) fn font_hash(&self) -> u64 {
        self.font_hash
    }

    /// **命中点**：块文本 → `(Item, Token)`。命中直接克隆，未命中调整形路线后写入。
    ///
    /// 返回值与 `line::tokenize_items_shaped` **逐字段相同**：未命中路径就是调它；
    /// 命中路径回放同一份产物。`available` 不进键（断行在外面照跑，见模块文档）。
    ///
    /// `measure` 是 cmap 回退路径的回调（`None` = 整形器不可用时降级）。它**不参与**
    /// 键：整形器可用时回调根本没人调；整形器不可用时上层不会带缓存进来
    /// （`build_one` 只在 `shaper.is_some()` 时查缓存）。
    pub(crate) fn tokenize(
        &mut self,
        text: &str,
        em: Length,
        available: Length,
        shaper: &dyn Shaper,
        features: &ShapeFeatures,
        measure: &mut dyn FnMut(char) -> Option<Length>,
    ) -> (Vec<Item>, Vec<Token>) {
        let key = ShapeKey::new(self.font_hash, em.milli(), features, text);
        self.tick = self.tick.wrapping_add(1);
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.tick = self.tick;
            return (entry.payload.items.clone(), entry.payload.tokens.clone());
        }
        let (items, tokens) =
            crate::line::tokenize_items_shaped(text, em, available, shaper, features, measure);
        let bytes = Self::entry_bytes(items.len(), tokens.len());
        if bytes <= MAX_BYTES {
            let entry = Entry {
                payload: Payload {
                    items: items.clone(),
                    tokens: tokens.clone(),
                },
                tick: self.tick,
                bytes,
            };
            if let Some(old) = self.entries.insert(key, entry) {
                self.bytes = self.bytes.saturating_sub(old.bytes);
            }
            self.bytes = self.bytes.saturating_add(bytes);
            self.evict_to_budget();
        }
        (items, tokens)
    }

    /// 一条缓存项的估算占用（`Item`/`Token` 都无堆分配，见模块文档）。
    fn entry_bytes(items: usize, tokens: usize) -> usize {
        // 键 + 表项 + 两个 Vec 的头部开销，粗估一个固定值即可（不追求精确）
        const OVERHEAD: usize = 128;
        std::mem::size_of::<ShapeKey>()
            .saturating_add(OVERHEAD)
            .saturating_add(items.saturating_mul(std::mem::size_of::<Item>()))
            .saturating_add(tokens.saturating_mul(std::mem::size_of::<Token>()))
    }

    /// 按"最久未命中"淘汰，直到估算占用回到 [`MAX_BYTES`] 内。
    ///
    /// 用线性扫描找最小 tick：缓存条目数是"文档块数量级"（几十到几千），
    /// 每次插入的淘汰次数通常为 0–1，线性扫描比维护堆更简单且无额外分配。
    fn evict_to_budget(&mut self) {
        while self.bytes > MAX_BYTES && !self.entries.is_empty() {
            let victim = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.tick)
                .map(|(key, _)| *key);
            let Some(victim) = victim else {
                break;
            };
            if let Some(removed) = self.entries.remove(&victim) {
                self.bytes = self.bytes.saturating_sub(removed.bytes);
            }
        }
    }

    /// 测试专用：按**给定**占用写入一条假数据，用来验证 LRU 预算（不分配真字形）。
    #[cfg(test)]
    fn insert_fake(&mut self, key: ShapeKey, tokens: usize, bytes: usize) {
        // 与 `tokenize` 同一条门槛：单条超上限时不缓存（测试要能验证它）。
        if bytes > MAX_BYTES {
            return;
        }
        self.tick = self.tick.wrapping_add(1);
        let entry = Entry {
            payload: Payload {
                items: Vec::new(),
                tokens: Vec::with_capacity(tokens.min(4)),
            },
            tick: self.tick,
            bytes,
        };
        if let Some(old) = self.entries.insert(key, entry) {
            self.bytes = self.bytes.saturating_sub(old.bytes);
        }
        self.bytes = self.bytes.saturating_add(bytes);
        self.evict_to_budget();
    }

    /// 测试专用：判某键是否还在缓存里。
    #[cfg(test)]
    fn contains(&self, key: &ShapeKey) -> bool {
        self.entries.contains_key(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::features::ShapeFeatures;

    /// 造一个可区分的键（测试只关心键/LRU，不关心内容）。
    fn key(font_hash: u64, size: i32, features: &ShapeFeatures, text: &str) -> ShapeKey {
        ShapeKey::new(font_hash, size, features, text)
    }

    #[test]
    fn test_shape_cache_key_is_deterministic() {
        // 验收判据（engine-capability-spec §3.3.4-2）：同输入两次运行 key 逐字节相同。
        let features = ShapeFeatures::kernel_default();
        let a = key(7, 10_500, &features, "中文排版引擎");
        let b = key(7, 10_500, &features, "中文排版引擎");
        assert_eq!(a, b, "同输入的缓存键必须逐字段相同（STD-T02）");
        // 特征集合等价（构造顺序不同）→ 键相同：位图按有序 tag 表算，不依赖写入顺序。
        let reversed = ShapeFeatures::none().with("liga", true).with("kern", true);
        assert_eq!(
            key(7, 10_500, &reversed, "x"),
            key(7, 10_500, &features, "x"),
            "特性集合等价时键必须相同（与写入顺序无关）"
        );
    }

    #[test]
    fn test_shape_cache_key_fields_all_participate() {
        let features = ShapeFeatures::kernel_default();
        let base = key(7, 10_500, &features, "abc");
        assert_ne!(
            base,
            key(8, 10_500, &features, "abc"),
            "font_hash 必须参与键"
        );
        assert_ne!(base, key(7, 10_501, &features, "abc"), "字号必须参与键");
        assert_ne!(base, key(7, 10_500, &features, "abd"), "文本必须参与键");
        assert_ne!(
            base,
            key(7, 10_500, &features.with("kern", false), "abc"),
            "特性值必须参与键（显式 0 ≠ 未指定）"
        );
    }

    #[test]
    fn test_shape_cache_key_hash_is_well_known_fnv() {
        // FNV-1a 64 的空串值是公开常数，钉住"没有混入实现细节"。
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn test_shape_cache_evicts_by_lru_within_budget() {
        let mut cache = ShapeCache::new(1);
        let features = ShapeFeatures::kernel_default();
        // 每条 10 MiB 估算：4 条 = 40 MiB > 32 MiB → 必须淘汰最久未命中者。
        let step = MAX_BYTES / 3 + 1; // 3 条就超预算
        for i in 0..4u32 {
            cache.insert_fake(
                key(1, i as i32 + 1, &features, "块"),
                usize::from(1u16),
                step,
            );
        }
        assert!(
            cache.bytes <= MAX_BYTES,
            "LRU 淘汰后估算占用必须回到 32 MiB 内（实测 {}）",
            cache.bytes
        );
        // 最老的两条被淘汰，最新的两条还在。
        assert!(
            cache.contains(&key(1, 4, &features, "块")),
            "最新写入的条目必须还在"
        );
        assert!(
            !cache.contains(&key(1, 1, &features, "块")),
            "最久未命中的条目必须被淘汰"
        );
        // 命中会刷新 tick：命中"最老但还在"的那条，再插一条大的，它不该被淘汰。
        let hot = key(1, 3, &features, "块");
        assert!(cache.contains(&hot));
        let entry = cache.entries.get_mut(&hot);
        if let Some(entry) = entry {
            cache.tick = cache.tick.wrapping_add(1);
            entry.tick = cache.tick;
        }
        cache.insert_fake(key(1, 99, &features, "块"), 1, step);
        assert!(
            cache.contains(&hot),
            "最近命中过的条目必须晚于更老的条目被淘汰"
        );
    }

    #[test]
    fn test_shape_cache_skips_oversized_entry() {
        // 单条就超上限的块不缓存：否则"缓存一条就爆预算"。
        let mut cache = ShapeCache::new(1);
        let oversized = ShapeKey::new(1, 1, &ShapeFeatures::none(), "超长的块");
        assert!(ShapeCache::entry_bytes(0, 0) < MAX_BYTES);
        // 直接检查门槛逻辑：`tokenize` 里 `bytes > MAX_BYTES` 不写入。
        assert!(
            ShapeCache::entry_bytes(0, MAX_BYTES) > MAX_BYTES,
            "按 Token 体积估算，超大条目必须被判超预算"
        );
        cache.insert_fake(oversized, 1, MAX_BYTES + 1);
        assert!(
            !cache.contains(&oversized),
            "超过上限的单条不得留存在缓存里"
        );
    }
}
