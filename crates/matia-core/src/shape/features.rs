// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! OpenType **特性开关**（ADR-0018 第 5 项，T-25）。
//!
//! 整形引擎的 `features` 列表是"用哪个 GSUB/GPOS 特性、值多少"的指令表。本模块把它做成
//! **定长、有序、可 Copy** 的值类型，交给整形引擎时一次性展开成它的 `Feature` 数组。
//!
//! # 1. 为什么不是 `Vec<String>`
//!
//! 直觉写法是 `Vec<String>`（或者 `HashSet<String>`），两个都会踩坑：
//!
//! | 写法 | 问题 |
//! |---|---|
//! | `HashSet<String>` | 遍历顺序随机 → 展开出来的 feature 顺序不定 → **违反 STD-T02**（同输入两次字节相同） |
//! | `Vec<String>` 不排序 | 顺序随插入顺序变；`with("liga",..).with("kern",..)` 与反过来写产生两个"相等但不等价"的值 |
//! | `Vec<String>` 排序 | 顺序定了，但 **`PageSetup` 会失去 `Copy`**（见 §2） |
//!
//! 所以内部是 **`[ShapeTag; N]` + 值数组 + 长度**，**始终按 tag 字节序有序**。
//! 有序是**不变量**（不是约定）：所有修改都走 [`ShapeFeatures::with_value`]，它用
//! `binary_search` 找位置并原地插入，没有第二条写入路径能把顺序打乱。
//!
//! # 2. 为什么保持 `Copy`（而不是顺手改成 `Vec`）
//!
//! [`PageSetup`](crate::layout::PageSetup) 是**契约类型**（`test_contract_page_setup_fields` 钉着），
//! 而且是 `#[non_exhaustive] + Copy + Eq + Hash`。T-25 对它的授权是"**字段只增不删**"，
//! 不是"顺手把 `Copy` 摘掉"：
//!
//! - `layout.rs` 里三处 `setup: *setup` 与 `tests/page_overflow.rs` 的 `let mut big = *setup;`
//!   都依赖 `Copy`；摘掉就要改别人 owner 区的文件；
//! - T-22/T-23 正在并行改 `line/`、`layout/build.rs`，`Copy` 一变，他们手上的代码
//!   隔天就编不过。
//!
//! 代价是一个**容量上限** [`MAX_FEATURES`]（12）。今天的用量：中文默认 2（`kern` `liga`）、
//! 阿语强制 5（`init` `medi` `fina` `isol` `rlig`），叠加后 7；余量 5 个够放
//! `ss01`/`onum`/`pnum` 这种模板级开关。真要突破时 `with_value` 不报错也不丢已有序——
//! 它返回原值，调用方可用 [`ShapeFeatures::is_full`] 判断（**不静默截断某个 tag**，
//! 因为静默截断会让"某些段落莫名少一个特性"这种最难查的缺陷出现）。
//!
//! # 3. 值域：0 与 1 不是同一个意思
//!
//! | 写法 | 展开成 | 语义 |
//! |---|---|---|
//! | tag **不在**集合里 | 不下发该 tag | 用**字体/整形引擎的默认**（`kern`/`liga` 默认是开的） |
//! | tag 在集合里，值 `1` | `kern` | **强制**开 |
//! | tag 在集合里，值 `0` | `kern=0` | **强制**关 |
//!
//! 这不是咬文嚼字：`unspecified` 与 `0` 行为相反。D-04（中文默认开 `kern`/`liga`）落地时，
//! "关 kern"必须是**显式 0**，只把 tag 从列表里删掉是关不掉的（T-20 spike 实测：
//! 空列表下 HB 仍然 kern，`A` 的 advance 6153；要拿到 7539 必须显式 `kern=0`）。
//!
//! # 4. 脚本强制项（阿语）与用户设置的关系
//!
//! [`ShapeFeatures::for_script`] 给的是**基线**（该脚本该开的都开）；真正生效的集合是
//! [`ShapeFeatures::effective_for`] = 用户设置 ⊕ **强制项**，且**强制项永远赢**。
//!
//! 为什么不让它"可关"：`init`/`medi`/`fina`/`isol` 关掉不是"少个装饰"，是把阿拉伯文
//! 排成**散字母**（`س ل ا م` 而不是 `سلام`）—— 属于"比报错更坏的静默错误"。
//! ADR-0018 §5 的原话是"阿拉伯文**必须**开"，因此这里做成结构性保证，不是文档约定。
//!
//! # 5. 与 `spec §3.3.5` 的差异（口径必须写清）
//!
//! `engine-capability-spec.md` §3.3.5 的草案签名是 `FeatureBits(u64)` 位图。落地改成
//! **tag 数组**，理由：位图只能表达"固定的那几个已知 tag"，而 `ss01`..`ss20`、`cv01`..`cv99`、
//! 以及模板级的任意 4 字节 tag 必须能表达（ADR-0018 §5 明确说"`ss01`/`onum` 这类要由模板
//! 控制"）。位图 + 开放 tag 集合的组合不存在，除非退化成"位图 + 溢出表"，那还不如直接
//! 用有序 tag 表。**验收判据一条没少**（阿语强制 / `ss01` 按需 / 契约测试更新）。

use crate::shape::script::Script;
use harfrust::{Feature, Tag};

/// 一个集合里最多放多少个 tag（见模块文档 §2：容量上限是保持 `Copy` 的代价）。
pub const MAX_FEATURES: usize = 12;

/// 一个 OpenType 特性 tag：**恰好 4 字节**。
///
/// OpenType 规范里 tag 就是 4 字节（不足 4 字节按 `U+0020` 右补空格，`hb_tag_from_string`
/// 同此约定）。做成定长字节数组而不是 `String`，是为了 `Copy` + 可排序 + 可做缓存键。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShapeTag([u8; 4]);

impl ShapeTag {
    /// 空槽占位（长度之外的槽不参与比较，见 [`ShapeFeatures`] 的 `PartialEq`）。
    const EMPTY: ShapeTag = ShapeTag([b' '; 4]);

    /// 解析一个 tag（1–4 字节可打印 ASCII，不足右补空格）。
    ///
    /// 返回 `None` 的三种输入：空串、超过 4 字节、含不可打印/非 ASCII 字节。
    /// **不 panic、不截断**：截断会让 `"kernx"` 悄悄变成 `"kern"`。
    ///
    /// # Examples
    ///
    /// ```
    /// use matia_core::shape::features::ShapeTag;
    ///
    /// // 4 字节 tag 原样保留（用 bytes() 比较：它是 Copy，不借 tag）
    /// assert_eq!(ShapeTag::parse("kern").map(|t| t.bytes()), Some(*b"kern"));
    /// // 不足 4 字节按 OpenType 约定**右补空格**
    /// assert_eq!(ShapeTag::parse("cv1").map(|t| t.bytes()), Some(*b"cv1 "));
    /// // 空串 / 超长 / 非 ASCII 一律拒绝（不截断、不猜）
    /// assert!(ShapeTag::parse("").is_none());
    /// assert!(ShapeTag::parse("kernx").is_none());
    /// assert!(ShapeTag::parse("ké").is_none());
    /// ```
    #[must_use]
    pub fn parse(tag: &str) -> Option<Self> {
        let bytes = tag.as_bytes();
        if bytes.is_empty() || bytes.len() > 4 {
            return None;
        }
        let mut out = [b' '; 4];
        for (i, b) in bytes.iter().enumerate() {
            if !(0x20..=0x7E).contains(b) {
                return None;
            }
            out[i] = *b;
        }
        Some(ShapeTag(out))
    }

    /// 原始 4 字节（给缓存键/调试用）。
    #[must_use]
    pub fn bytes(self) -> [u8; 4] {
        self.0
    }

    /// tag 的字符串形式（4 字符；不足 4 字符的输入已右补空格）。
    ///
    /// 不返回 `Option`：构造时已限定 `0x20..=0x7E`，UTF-8 校验**不可能**失败；
    /// 走不到的分支返回 `""` 而不是 panic（H1：core 不许 panic）。
    #[must_use]
    pub fn as_str(&self) -> &str {
        // `unwrap_or_default()`：不 panic、不是 `unwrap()`（H1/R2 都不碰）
        core::str::from_utf8(&self.0).unwrap_or_default()
    }
}

/// 一组 OpenType 特性开关：**有序、定长、`Copy`**。
///
/// 内部不变量（所有方法都维持，测试 `test_features_tags_are_sorted_and_deduped` 钉着）：
///
/// 1. `tags[..len]` 严格按字节序**升序**且**无重复**；
/// 2. `tags[len..]` 是占位（[`ShapeTag::EMPTY`]），不参与 `PartialEq`/`Hash`/迭代。
///
/// # Examples
///
/// ```
/// use matia_core::shape::features::ShapeFeatures;
///
/// // D-04：中文默认开 kern + liga
/// let zh = ShapeFeatures::kernel_default();
/// assert_eq!(zh.get("kern"), Some(1));
/// assert_eq!(zh.get("liga"), Some(1));
/// assert_eq!(zh.get("ss01"), None);
///
/// // 关 kern 是**显式 0**，不是"删掉 tag"（两者语义相反）
/// let off = zh.with("kern", false);
/// assert_eq!(off.get("kern"), Some(0));
/// assert_eq!(off.get("liga"), Some(1));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ShapeFeatures {
    tags: [ShapeTag; MAX_FEATURES],
    values: [u8; MAX_FEATURES],
    len: u8,
}

impl Default for ShapeFeatures {
    /// 等价于 [`ShapeFeatures::kernel_default`]：D-04 已定"中文默认开 `kern`/`liga`"，
    /// 而默认页面设置是中文文档。脚本相关的部分由 [`ShapeFeatures::effective_for`] 补。
    fn default() -> Self {
        Self::kernel_default()
    }
}

impl ShapeFeatures {
    /// 空集合：一个 tag 都不下发 → 全部走字体/整形引擎的默认。
    ///
    /// 注意**不是**"全关"：字体默认开的特性（`kern`/`liga`）仍然是开的。
    /// 要关必须 [`ShapeFeatures::with`]`(tag, false)` 显式写 0。
    #[must_use]
    pub const fn none() -> Self {
        ShapeFeatures {
            tags: [ShapeTag::EMPTY; MAX_FEATURES],
            values: [0u8; MAX_FEATURES],
            len: 0,
        }
    }

    /// D-04 的落地点：`kern` + `liga` 都开（中文默认）。
    ///
    /// 为什么这两个：`kern` 管字距（西文 `AV` 这类对，思源宋体 @10.5pt 实测 `A` 的
    /// advance 7539 → 6153 milli，压掉 1386）；`liga` 管标准连字（`fi`/`fl` 等）。
    /// 两者都是"排版质量的一半"，且**不改变字形含义**，所以可以默认开；
    /// 而 `ss01`/`onum` 这类会换字形形状的，必须由模板显式请求。
    #[must_use]
    pub fn kernel_default() -> Self {
        Self::none().with("kern", true).with("liga", true)
    }

    /// 某个脚本该有的**基线**特性集合 = `kern`/`liga` ∪ 该脚本的强制项。
    ///
    /// | script | 基线 |
    /// |---|---|
    /// | Latin / Han / Common / Other / Hebrew | `kern` + `liga` |
    /// | Arabic | `kern` + `liga` + `init` `medi` `fina` `isol` `rlig` |
    ///
    /// 阿语强制项为什么不在这儿区分"可关"：见 [`ShapeFeatures::effective_for`] ——
    /// 这里给的是基线，强制性的保证在 `effective_for` 里（那里才是"关不掉"的位置）。
    #[must_use]
    pub fn for_script(script: Script) -> Self {
        Self::kernel_default().effective_for(script)
    }

    /// 真正生效的集合：`self` ⊕ 该脚本的**强制项**，**强制项永远赢**。
    ///
    /// 阿语的 5 项（`init` `medi` `fina` `isol` `rlig`）在这里被无条件打开，
    /// 即使 `self` 里写了 `init=0`。这条是结构性保证（spec §3.3.5 验收判据 1）：
    /// 静默关掉 = 阿语排成散字母，比报错更坏。
    ///
    /// # Examples
    ///
    /// ```
    /// use matia_core::shape::features::ShapeFeatures;
    /// use matia_core::shape::script::Script;
    ///
    /// // 用户什么都没配，但阿语该有的连写特性仍然全在
    /// let effective = ShapeFeatures::none().effective_for(Script::Arabic);
    /// for tag in ["init", "medi", "fina", "isol", "rlig"] {
    ///     assert_eq!(effective.get(tag), Some(1), "{tag} 必须生效");
    /// }
    ///
    /// // 用户显式要关，也关不掉
    /// let stubborn = ShapeFeatures::none()
    ///     .with("init", false)
    ///     .effective_for(Script::Arabic);
    /// assert_eq!(stubborn.get("init"), Some(1));
    /// ```
    #[must_use]
    pub fn effective_for(&self, script: Script) -> Self {
        let mut out = *self;
        let required = Self::mandatory_for(script);
        let n = required.len as usize;
        for i in 0..n {
            // 值用 1：强制项一律"开"，不允许被设成 0 或别的值
            out = out.with_value(required.tags[i].as_str(), 1);
        }
        out
    }

    /// 单个特性开关（`on = false` 是**显式 0**，见模块文档 §3）。
    ///
    /// tag 非法（见 [`ShapeTag::parse`]）时返回原值不变 —— 不 panic，也不猜。
    ///
    /// # Examples
    ///
    /// ```
    /// use matia_core::shape::features::ShapeFeatures;
    ///
    /// let f = ShapeFeatures::none().with("kern", true).with("liga", false);
    /// assert_eq!(f.get("kern"), Some(1));
    /// assert_eq!(f.get("liga"), Some(0));
    /// ```
    #[must_use]
    pub fn with(&self, tag: &str, on: bool) -> Self {
        self.with_value(tag, u8::from(on))
    }

    /// 同 [`ShapeFeatures::with`]，但值可以是 `0..=255`（`aalt=2` 这类多值特性要用）。
    ///
    /// 集合满（[`MAX_FEATURES`]）且是新 tag 时返回原值不变（见 [`ShapeFeatures::is_full`]）；
    /// 已存在的 tag 改值不受容量限制。
    #[must_use]
    pub fn with_value(&self, tag: &str, value: u8) -> Self {
        let Some(want) = ShapeTag::parse(tag) else {
            return *self;
        };
        let mut out = *self;
        let n = out.len as usize;
        match out.tags[..n].binary_search(&want) {
            Ok(i) => out.values[i] = value,
            Err(at) => {
                if n >= MAX_FEATURES {
                    return out;
                }
                // 有序插入：从尾部整体右移一格
                let mut i = n;
                while i > at {
                    out.tags[i] = out.tags[i - 1];
                    out.values[i] = out.values[i - 1];
                    i -= 1;
                }
                out.tags[at] = want;
                out.values[at] = value;
                out.len += 1;
            }
        }
        out
    }

    /// 取某个 tag 的当前值（`None` = 不在集合里 = 走字体默认）。
    #[must_use]
    pub fn get(&self, tag: &str) -> Option<u8> {
        let want = ShapeTag::parse(tag)?;
        let n = self.len as usize;
        match self.tags[..n].binary_search(&want) {
            Ok(i) => Some(self.values[i]),
            Err(_) => None,
        }
    }

    /// 按 tag 升序遍历 `(tag, 值)` —— 顺序**只**由 tag 字节序决定，与写入顺序无关。
    pub fn entries(&self) -> impl Iterator<Item = (&str, u8)> + '_ {
        let n = self.len as usize;
        self.tags[..n]
            .iter()
            .zip(self.values[..n].iter())
            .map(|(t, v)| (t.as_str(), *v))
    }

    /// tag 个数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.len as usize
    }

    /// 是否一个 tag 都没有（= 全走字体默认）。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// 是否已满（[`MAX_FEATURES`]）：满了之后新增 tag 会被忽略，已存在的改值仍然生效。
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.len as usize >= MAX_FEATURES
    }

    /// 展开成整形引擎的 `Feature` 数组（按 tag 升序，同一输入两次调用**逐字节相同**）。
    ///
    /// 这是本模块与整形库之间**唯一**的边界：`ShapeFeatures` 本身不认识整形库的类型，
    /// 换库只改这一个函数。值一律取 `u8` → `u32`（整数提升，不过浮点）。
    #[must_use]
    pub fn ot_features(&self) -> Vec<Feature> {
        let n = self.len as usize;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            out.push(Feature::new(
                Tag::new(&self.tags[i].bytes()),
                u32::from(self.values[i]),
                ..,
            ));
        }
        out
    }

    /// 某脚本的**强制**特性（用户关不掉的那些）。私有：对外只暴露"生效集合"，
    /// 免得调用方拿到强制项后自己拼，绕过 [`ShapeFeatures::effective_for`] 的保证。
    fn mandatory_for(script: Script) -> Self {
        match script {
            // ADR-0018 §5：init/medi/fina/isol 是阿拉伯文的四形态（起/中/尾/独），
            // rlig 是**必须**连字（lam-alef 这类），关掉会出现"不该分开的字分开"。
            Script::Arabic => Self::none()
                .with("init", true)
                .with("medi", true)
                .with("fina", true)
                .with("isol", true)
                .with("rlig", true),
            _ => Self::none(),
        }
    }
}
