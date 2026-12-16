//! 插件文档 API 端口（T-066）：`NodeView` 只读拷贝 + 27 个 `doc.*` + `LayoutHooks` 注解层。
//!
//! 规格：`docs/dev/plugin-spec.md` §3.0–§3.5（签名与语义）、§3.12（27 个方法的分类与
//! Tier B 表）、§3.15（Tier B 三条硬约束）、§4.5（`after_layout` 红线）；
//! `docs/adr/0021-plugin-runtime-architecture.md` §6；`AGENTS.md` 的 H4 细则。
//!
//! # 这一层为什么在 presenter，且**不依赖** `matia-plugin`
//!
//! 依赖方向是 `matia-plugin → {core, presenter}`（ADR-0006 / ADR-0019）。本文件是
//! **宿主侧**的文档 API 端口：插件运行时（T-063 的 worker/RPC）把 `doc.*` RPC 翻译成
//! 这里的调用，presenter 只依赖 `matia-core` 的 `Tree`/`LayoutResult`。因此 CLI/FFI
//! 不会被追着背一个 Python 运行时，`matia-plugin` 也不会与 presenter 形成环。
//!
//! # H4 边界（红线，机械可检）
//!
//! 插件能看到的只有**只读拷贝** [`NodeView`] 与**命令式写接口**（[`DocumentApi`]）。
//! 本文件的公开签名里不出现 `Tree`/`Node` 的引用、可写句柄或裸指针；`Tree` 只在
//! [`HostDocument`] 的私有字段与 `impl` 内部的私有助手函数里出现。
//! 判据：`crates/matia-presenter/tests/plugin_api.rs::test_plugin_api_never_exposes_tree`
//! （编译期 `'static` 断言 + 源码静态断言）与工作拆分里的 grep。
//!
//! 一次插件调用 = 一个事务 = 一个 [`Patch`]（`PatchSource::Plugin(plugin_id)`），
//! 由宿主在事务边界算 diff；插件自己只回"我做完了"（[`HostDocApi::commit`]）。
//!
//! # 27 个 `doc.*` 方法（§3.12 的口径）
//!
//! | 分类 | 数量 | 方法 |
//! |---|---|---|
//! | 只读查询 | 12 | [`DocumentApi::root`] · [`get`](DocumentApi::get) · [`exists`](DocumentApi::exists) · [`select`](DocumentApi::select) · [`children`](DocumentApi::children) · [`parent`](DocumentApi::parent) · [`ancestors`](DocumentApi::ancestors) · [`siblings`](DocumentApi::siblings) · [`text`](DocumentApi::text) · [`count`](DocumentApi::count) · [`nearest`](DocumentApi::nearest) · [`info`](DocumentApi::info) |
//! | 遍历 | 3 | [`walk`](DocumentApi::walk) · [`path`](DocumentApi::path) · [`index_path`](DocumentApi::index_path) |
//! | 写入 | 9 | [`insert`](DocumentApi::insert) · [`insert_many`](DocumentApi::insert_many) · [`update`](DocumentApi::update) · [`set_props`](DocumentApi::set_props) · [`remove_props`](DocumentApi::remove_props) · [`delete`](DocumentApi::delete) · [`move_node`](DocumentApi::move_node) · [`duplicate`](DocumentApi::duplicate) · [`replace_text`](DocumentApi::replace_text) |
//! | 事务/撤销 | 3 | [`transaction`](DocumentApi::transaction) · [`undo_label`](DocumentApi::undo_label) · [`history_depth`](DocumentApi::history_depth) |
//!
//! # Tier B 三档（§3.12 的逐条可用性表 + §3.15 的三条硬约束）
//!
//! [`Tier::B`]（鸿蒙铁 RustPython-on-wasmi）下，机制性不可用的**三种形态**直接拒绝并发
//! `MT-7034 tier_b_bulk`：
//!
//! - `doc.walk(..)`（整树遍历 = 逐节点跨边界，wasmi 上实测 11.57 ms/节点）；
//! - `doc.select(..)`（全量选择 = 把整篇文档搬进 Python，正是 §6.1-1 禁止的数据加工）；
//! - `doc.text(id, deep=true)`（整棵子树文本拼成一个字符串）。
//!
//! 另三个方法受 [`TIER_B_NODE_LIMIT`]（**128**，推导见 §3.15.2）的**单钩子累计**预算：
//! `doc.children` / `doc.siblings` / `doc.insert_many`。超限同样 `MT-7034`。
//! 预算按**钩子**记（一次 `HostDocApi` 会话 = 一次钩子调用），不按调用记：
//! 一个钩子里调 10 次 `children`、累计超过 128 个节点照样拒绝（§3.15.1 口径 2）。
//!
//! **比 §3.12 更严的一处（有意，写在这里）**：§3.12 允许 `select(limit ≤ 128)` 与
//! `walk(start+kind+limit ≤ 128)` 作为"有条件"形态。本端口 v1 **整方法拒绝**，理由：
//! 宿主侧选择器 `matia.compute`（T-068）尚未落地前，任何"limit 参数"都可能被调用方
//! 用成"先拷 128 个再在 Python 里循环"，而 §3.15.1 禁的是**搬运量**不是函数名。
//! 等 T-068 的宿主侧选择器落地后，这两个方法改由 `matia.compute` 承接，限制只会更松。
//!
//! # 属性通道（P1 / S-08）的 v1 降级（照 §3.13 执行，不是留空）
//!
//! `plugin-spec.md` §3.13 的决定：v1 的 `matia.capabilities()` **不含** `"doc.props"`，
//! 属性相关的 4 个 API（`select(props=…)`、`update(props=…)`、`set_props`、
//! `remove_props`）**调用即 `MT-7012 props_channel_absent`**，`NodeView.props` 恒为空映射。
//! 注意：`matia-core` 的 v4 已经有**块级 `NodeProps`**（D-11，六个定长字段），但它是
//! 排版契约、不是插件面承诺的任意 `Mapping[str, str]`，两者不是同一个通道——所以这里
//! 按 §3.13 的已裁决降级执行，不擅自把 `NodeProps` 映射成插件属性（那会造第二个来源）。
//!
//! # `LayoutHooks` 注解层（§4.5 红线）
//!
//! `after_layout` 只回 [`Annotation`]（page / block / rect / kind），签名里**只可能读**
//! 排版结果：参数不可变，返回类型里也没有几何。想改版面 → 改文档 + 触发重排，
//! 不许 patch `LayoutResult`（否则 PDF/SVG/HTML 三形态同源当场失效）。
//! 判据：`tests/plugin_api.rs::test_layout_hook_cannot_change_geometry`。
//!
//! # 事务与撤销（§3.5）
//!
//! - 写操作先进**工作树**（`TxnState`），读己之写；[`HostDocApi::commit`] 时用
//!   `Patch::from_diff(before, working)` 算**一次** diff，`source = PatchSource::Plugin(id)`；
//! - 未 commit 就 drop（插件崩溃/超时）→ 工作树丢弃，宿主 `Tree` 与调用前逐字段相等；
//! - 一次事务 patch 字节 > [`MAX_PLUGIN_PATCH_BYTES`]（8 MiB，§3.5 R5）→ `MT-7018` 并回滚；
//! - 插件 patch 一律不合并（§3.5 R4，T-065 的 `mergeable` 已实现）。
#![deny(missing_docs)]

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use matia_core::doc::{Node, NodeProps, Tree, SUPPORTED_FORMAT};
use matia_core::geom::Length;
use matia_core::layout::{BlockId, LayoutResult};

use crate::undo::{apply_patch, Direction, Patch, PatchSource, UndoStack};

/// Tier B（鸿蒙，RustPython-on-wasmi）**单次钩子内累计搬进插件的节点数上限**（128）。
///
/// 推导（`plugin-spec.md` §3.15.2，可复算）：桌面 wasmtime 1.31 ms/节点、鸿蒙 wasmi
/// 11.57 ms/节点；钩子预算 200 ms / 2000 ms → 152 / 172 节点，取小再留 ~15% 余量 = 128。
/// 验算：128 × 1.31 = 168 ms ≤ 200 ms；128 × 11.57 = 1.48 s ≤ 2.0 s。
///
/// **这是"单次调用/单次钩子内累计"的上限，不是"整篇文档可以有 128 个节点"。**
pub const TIER_B_NODE_LIMIT: usize = 128;

/// 一次插件事务的 patch 字节上限 = 8 MiB（`plugin-spec.md` §3.5 R5）。
///
/// 撤销栈预算是全局的 64 MiB（[`crate::undo::MAX_UNDO_BYTES`]），一个插件不能吃掉
/// 1/4 以上；超限拒绝提交并回滚，报 `MT-7018 patch_too_large`。
pub const MAX_PLUGIN_PATCH_BYTES: usize = 8 << 20;

/// 插件可见的 API 版本（`plugin-spec.md` §6.1 的 `api_version`）。
pub const PLUGIN_API_VERSION: &str = "1.0";

// ─────────────────────────────────────────────────────────────────────────────
// 权限（GrantSet）
// ─────────────────────────────────────────────────────────────────────────────

/// presenter 识别的插件权限，含文档端口与五域能力矩阵。
///
/// 为什么 presenter 自己再定义一份而不是 `use matia_plugin::Permission`：
/// 依赖方向禁止 presenter 依赖插件运行时（否则 CLI/FFI 全部被迫背 Python 运行时）。
/// 规范名见 `plugin-security.md` §2.1、`plugin-spec.md` §3.12 与
/// `plugin-capability-model.md` §2。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PluginPermission {
    /// `doc.read`：读当前文档（**最低门槛**；27 个方法里有 15 个只需要它）
    DocRead,
    /// `doc.write`：写文档（走事务/撤销）
    DocWrite,
    /// `ui.menu`：加菜单项（本端口只做权限形状，UI 扩展点见 `plugin_desc`）
    UiMenu,
    /// `fs.read`：读文件（沙箱内）
    FsRead,
    /// `fs.write`：写文件（沙箱内）
    FsWrite,
    /// `net`：出网（白名单主机）
    Net,
    /// `exec`：启动外部程序
    Exec,
    /// `ui.selection`：**写**选区（读选区只需要 `doc.read`，见 `plugin-spec.md` §3.12）
    UiSelection,
    /// `layout.read`：读排版结果。
    LayoutRead,
    /// `export.pdf`：生成 PDF 字节。
    ExportPdf,
    /// `export.svg`：生成 SVG 字节。
    ExportSvg,
    /// `export.html`：生成 HTML 字节。
    ExportHtml,
    /// `graphics.write`：使用矢量编辑能力。
    GraphicsWrite,
    /// `image.read`：读取图像资源。
    ImageRead,
    /// `image.write`：创建或变换图像资源。
    ImageWrite,
    /// `anim.write`：编辑动画资源。
    AnimWrite,
    /// `ui.workspace`：注册声明式面板和工作区。
    UiWorkspace,
}

impl PluginPermission {
    /// 全部 presenter 权限，既有权限保持原顺序。
    pub fn all() -> [PluginPermission; 17] {
        [
            PluginPermission::DocRead,
            PluginPermission::DocWrite,
            PluginPermission::UiMenu,
            PluginPermission::FsRead,
            PluginPermission::FsWrite,
            PluginPermission::Net,
            PluginPermission::Exec,
            PluginPermission::UiSelection,
            PluginPermission::LayoutRead,
            PluginPermission::ExportPdf,
            PluginPermission::ExportSvg,
            PluginPermission::ExportHtml,
            PluginPermission::GraphicsWrite,
            PluginPermission::ImageRead,
            PluginPermission::ImageWrite,
            PluginPermission::AnimWrite,
            PluginPermission::UiWorkspace,
        ]
    }

    /// 清单/错误文案里的规范名（`"doc.read"` 等；与 `plugin.toml` 的字符串逐字一致）。
    pub fn as_str(self) -> &'static str {
        match self {
            PluginPermission::DocRead => "doc.read",
            PluginPermission::DocWrite => "doc.write",
            PluginPermission::UiMenu => "ui.menu",
            PluginPermission::FsRead => "fs.read",
            PluginPermission::FsWrite => "fs.write",
            PluginPermission::Net => "net",
            PluginPermission::Exec => "exec",
            PluginPermission::UiSelection => "ui.selection",
            PluginPermission::LayoutRead => "layout.read",
            PluginPermission::ExportPdf => "export.pdf",
            PluginPermission::ExportSvg => "export.svg",
            PluginPermission::ExportHtml => "export.html",
            PluginPermission::GraphicsWrite => "graphics.write",
            PluginPermission::ImageRead => "image.read",
            PluginPermission::ImageWrite => "image.write",
            PluginPermission::AnimWrite => "anim.write",
            PluginPermission::UiWorkspace => "ui.workspace",
        }
    }
}

/// 宿主授予某个插件的权限集合。**默认拒绝**：空集合拒绝一切（`plugin-security.md` §2.1）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GrantSet {
    granted: BTreeSet<PluginPermission>,
}

impl GrantSet {
    /// 空集合（默认拒绝；`plugin-security.md` 的"未知能力必须拒绝"在宿主侧的落点）。
    pub fn empty() -> Self {
        Self::default()
    }

    /// 全授权（只用于宿主测试与 `Tier::A` 的内置插件；真实插件走安装期授权）。
    pub fn all() -> Self {
        Self::from_permissions(&PluginPermission::all())
    }

    /// 从权限列表构造（重复项自动合并）。
    pub fn from_permissions(permissions: &[PluginPermission]) -> Self {
        let mut granted = BTreeSet::new();
        for permission in permissions {
            granted.insert(*permission);
        }
        Self { granted }
    }

    /// 是否包含某个权限。
    pub fn contains(&self, permission: PluginPermission) -> bool {
        self.granted.contains(&permission)
    }

    /// 校验一个权限：没有就 `MT-7003`（**默认拒绝**，detail 里点名缺哪个权限）。
    pub fn check(&self, permission: PluginPermission) -> Result<(), PluginApiError> {
        if self.contains(permission) {
            Ok(())
        } else {
            Err(PluginApiError::new(
                PluginApiCode::PermissionDenied,
                format!("permission={}（未获授权；默认拒绝）", permission.as_str()),
            ))
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 错误（MT-70xx）
// ─────────────────────────────────────────────────────────────────────────────

/// 插件文档 API 的错误码（`plugin-spec.md` §3 / §4.1 / §3.15 已分配的编号）。
///
/// **不新增 `matia_core::error::Code` 变体、不依赖 `matia-plugin`**：插件错误码住在
/// 自己的类型里（与 T-063 的 `PluginErrorCode` 同一条纪律），由 UI 层按编号取 i18n。
/// 单一真源 `docs/dev/engine-capability-spec.md` §9.5 目前只登记到 `MT-7006`，
/// `7007..7034` 是 `plugin-spec.md` §10.3 的预留段——本类型用到的编号全部已在
/// `plugin-spec.md` 正文里写死语义，未自造任何新编号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum PluginApiCode {
    /// `MT-7003` 权限未授予（**默认拒绝**）
    PermissionDenied = 7003,
    /// `MT-7010` 文档结构/引用非法：没有唯一的 `Document` 根，或引用了不存在的节点/父节点
    ///
    /// `plugin-spec.md` §3.1 把 7010 写作 `doc_malformed`；`plugin-examples.md` 的参考
    /// Mock 宿主把"不存在的 node/parent"也用它（`no_such_node` / `no_such_parent`）。
    /// 两者都是"引用非法"，本端口合并到这一个变体、detail 里区分。
    InvalidReference = 7010,
    /// `MT-7012` 属性通道未落地（P1 / S-08 之前的已裁决降级，§3.13）
    PropsChannelAbsent = 7012,
    /// `MT-7013` 显式 id 非法或重复（不符合 `^[a-z]+-[0-9]{4}$` / 已存在）
    DuplicateId = 7013,
    /// `MT-7014` 兄弟序号越界（含 v1 的 `insert` 只允许追加，§3.14）
    IndexOutOfRange = 7014,
    /// `MT-7015` `cascade=false` 但节点还有子节点（不静默"删父留孤儿子"）
    HasChildren = 7015,
    /// `MT-7016` 移动出环（`new_parent` 是自己或自己的后代，必须检测）
    Cycle = 7016,
    /// `MT-7017` 只读钩子里执行写操作（§4.1 的 S1/S3 状态）
    ReadOnlyHook = 7017,
    /// `MT-7018` 一次事务的 patch 超过 8 MiB（§3.5 R5，拒绝提交并回滚）
    PatchTooLarge = 7018,
    /// `MT-7034` Tier B 批量拒绝：三种不可用形态，或超过 [`TIER_B_NODE_LIMIT`]（§3.15）
    TierBBulk = 7034,
}

impl PluginApiCode {
    /// 错误编号的数字部分（`MT-` 之后，例如 `7034`）。
    pub fn number(self) -> u32 {
        self as u32
    }

    /// 完整编号字符串（`"MT-7034"`），UI/i18n 按它取文案。
    pub fn as_str(self) -> &'static str {
        match self {
            PluginApiCode::PermissionDenied => "MT-7003",
            PluginApiCode::InvalidReference => "MT-7010",
            PluginApiCode::PropsChannelAbsent => "MT-7012",
            PluginApiCode::DuplicateId => "MT-7013",
            PluginApiCode::IndexOutOfRange => "MT-7014",
            PluginApiCode::HasChildren => "MT-7015",
            PluginApiCode::Cycle => "MT-7016",
            PluginApiCode::ReadOnlyHook => "MT-7017",
            PluginApiCode::PatchTooLarge => "MT-7018",
            PluginApiCode::TierBBulk => "MT-7034",
        }
    }
}

/// 带编号的插件 API 错误。
///
/// 错误是**值**不是 `bool`（§3.0 P2）；`detail` 只放字段名/数值/权限名，**不得含
/// 用户文档内容**（STD-A15 允许 `detail` 放字段名与数值）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginApiError {
    /// 稳定错误码
    pub code: PluginApiCode,
    /// 最小上下文（字段名 / 数值 / 权限名 / 钩子名）
    pub detail: String,
}

impl PluginApiError {
    fn new(code: PluginApiCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }

    /// 错误编号的数字部分（`7034`），测试按它钉住（不按字符串比）。
    pub fn code(&self) -> u32 {
        self.code.number()
    }

    /// 完整编号字符串（`"MT-7034"`）。
    pub fn code_str(&self) -> &'static str {
        self.code.as_str()
    }
}

impl fmt::Display for PluginApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}：{}", self.code.as_str(), self.detail)
    }
}

impl std::error::Error for PluginApiError {}

// ─────────────────────────────────────────────────────────────────────────────
// 只读视图（NodeView / NodeSpec / DocInfo / 查询形状）
// ─────────────────────────────────────────────────────────────────────────────

/// 插件能看到的**只读节点快照**（`plugin-spec.md` §3.0 的 P1：只给视图，不给内存）。
///
/// 字段全部是 **own 值**（`String`/`usize`/`bool`/`BTreeMap`）：不持有节点引用、
/// 不持有指针、没有生命周期参数——`tests/plugin_api.rs` 用 `'static` 断言把它钉死。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeView {
    /// 节点 id（`前缀-4位序号`，如 `"ex-0042"`；§3.0 P5：id 是唯一地址）
    pub id: String,
    /// 节点类型（如 `"Exercise"`；引擎不认识的类型也在 `unknown` 里保留）
    pub kind: String,
    /// 自身文本（容器为空串）
    pub text: String,
    /// 父节点 id（根为 `None`）
    pub parent: Option<String>,
    /// 在父节点 children 里的序号（0 基，= 兄弟顺序）
    pub index: usize,
    /// 引擎不认识的类型（原样保留、插件也当不透明处理）
    pub unknown: bool,
    /// 属性通道（§3.13 的 v1 降级：**恒为空映射**，等 P1 / S-08 裁决后才有值）
    pub props: BTreeMap<String, String>,
}

/// 插件构造新节点的**唯一**入参形态（`plugin-spec.md` §3.3）。
///
/// 深拷贝进文档，不允许共享引用；`id = None` 时由宿主按 `kind` 前缀 + 全局单调序号分配
/// （`Paragraph→par`、`Exercise→ex` …，用尽 4 位序号后扩到 5 位、不回退）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeSpec {
    /// 必填；未知 kind 允许（引擎按 `unknown` 保留）
    pub kind: String,
    /// 叶子内容
    pub text: String,
    /// 属性（§3.13：v1 非空即 `MT-7012`）
    pub props: BTreeMap<String, String>,
    /// 子节点（深拷贝进文档；`deep` 语义见 §3.3）
    pub children: Vec<NodeSpec>,
    /// 显式 id：必须全局唯一且符合 `^[a-z]+-[0-9]{4}$`，否则 `MT-7013`
    pub id: Option<String>,
}

/// 文档摘要（`DocumentApi::info`，`plugin-spec.md` §3.1）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocInfo {
    /// 文档格式版本（v4 = 带块级属性的版本）
    pub format_version: u16,
    /// 节点总数（= `select()` 的长度，宿主侧算，数据不出宿主）
    pub node_count: usize,
    /// 文档路径（无路径的内存文档为 `None`）
    pub path: Option<String>,
    /// 是否有未保存改动
    pub dirty: bool,
    /// 宿主能力探测（§3.13：v1 不含 `"doc.props"`，因此这里为空集合）
    pub capabilities: BTreeSet<String>,
}

/// `doc.select` 的筛选条件（Python 侧的关键字参数，§3.1）。
///
/// 语义：`kind` 为"或"集合（`None` = 全部）；`props` 是**子集匹配**（不是精确相等，
/// 键不存在即不匹配）；`within` 限定子树（含自身）；`limit` 截断；顺序恒为文档顺序。
#[derive(Debug, Clone, Default)]
pub struct SelectFilter<'a> {
    /// 只保留这些 kind（`None` = 不限；空切片 = 一个都不留）
    pub kind: Option<&'a [&'a str]>,
    /// 给定 id 时等价于 `get`（不存在返回空列表，不抛异常）
    pub id: Option<&'a str>,
    /// 属性子集匹配（§3.13：v1 传非 `None` 即 `MT-7012`）
    pub props: Option<&'a BTreeMap<String, String>>,
    /// 限定子树根（含自身）
    pub within: Option<&'a str>,
    /// 截断（`None` = 不限）
    pub limit: Option<usize>,
}

/// `doc.walk` 的遍历顺序（`plugin-spec.md` §3.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalkOrder {
    /// 前序（父子孙）
    Pre,
    /// 后序（子孙父）
    Post,
    /// 直接按 `nodes` 顺序（文档顺序）
    Flat,
}

/// 选区快照（`ctx.selection`，`plugin-spec.md` §3.4 的**只读部分**）。
///
/// 只暴露块级粒度（`node_ids`）与纯文本（`text`），**不给字符偏移**：字符偏移是
/// layout 层的簇下标，插件拿它一定会错位（§3.4 的"选区的坐标"一条）。
/// 写选区需要 `ui.selection` 权限，走 [`HostDocApi::set_selection`]。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    node_ids: Vec<String>,
    text: String,
}

impl Selection {
    /// 选区文本（宿主给的纯文本；不给字符偏移）。
    pub fn text(&self) -> &str {
        &self.text
    }

    /// 与选区相交的块级节点 id（文档顺序）。
    pub fn node_ids(&self) -> &[String] {
        &self.node_ids
    }
}

/// 运行时档次（ADR-0021 §6：Tier A 桌面 CPython / Tier B 鸿蒙 wasm / Tier C 声明式）。
///
/// 本端口对 [`Tier::C`] 取与 [`Tier::B`] **相同（甚至更严）**的批量限制：Tier C 是
/// 声明式规则、没有解释器，正常情况下宿主不会为它开 `DocumentApi`；保留变体只为三档
/// 完整性，并让"误把 C 当 A 用"直接撞 `MT-7034` 而不是悄悄搬整篇文档。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// 桌面 CPython：27 个方法全部可用（只有 8 MiB patch 上限）
    A,
    /// 鸿蒙 RustPython-on-wasmi：三种批量形态拒绝 + 128 节点单钩子预算
    B,
    /// 声明式（无解释器）：保守取 B 的限制
    C,
}

// ─────────────────────────────────────────────────────────────────────────────
// DocumentApi：27 个 doc.* 的端口
// ─────────────────────────────────────────────────────────────────────────────

/// 插件文档 API 端口（27 个 `doc.*`，`plugin-spec.md` §3.12 的计数口径）。
///
/// 返回类型全部是 **own 值**（[`NodeView`] / `String` / `Vec<...>`），没有引用进文档
/// 模型；写方法只接受 id 与 [`NodeSpec`]，返回值只有新 id / 计数 / `()`。
/// 实现方（宿主）负责权限、Tier B 预算、事务与 diff。
pub trait DocumentApi {
    // ── 只读查询（12）──

    /// 唯一 `Document` 根；文档没有根/有多个根 → `MT-7010 doc_malformed`。
    fn root(&self) -> Result<NodeView, PluginApiError>;
    /// 按 id 取节点（不存在返回 `None`，不抛异常——查询不到是正常结果）。
    fn get(&self, node_id: &str) -> Result<Option<NodeView>, PluginApiError>;
    /// 节点是否存在（等价 `get(id).is_some()`，宿主可走索引）。
    fn exists(&self, node_id: &str) -> Result<bool, PluginApiError>;
    /// 条件查询（顺序恒为文档顺序；Tier B 下整方法 `MT-7034`，见模块文档）。
    fn select(&self, filter: SelectFilter<'_>) -> Result<Vec<NodeView>, PluginApiError>;
    /// 直接子节点（按 `index` 升序；Tier B 下计入 128 节点预算）。
    fn children(
        &self,
        parent_id: &str,
        kind: Option<&str>,
    ) -> Result<Vec<NodeView>, PluginApiError>;
    /// 父节点（根的父为 `None`）。
    fn parent(&self, node_id: &str) -> Result<Option<NodeView>, PluginApiError>;
    /// 祖先，由近及远（父、祖父、…、根；**不含自身**）。
    fn ancestors(&self, node_id: &str) -> Result<Vec<NodeView>, PluginApiError>;
    /// 同父兄弟（`include_self=true` 时含自身；Tier B 下计入 128 节点预算）。
    fn siblings(&self, node_id: &str, include_self: bool) -> Result<Vec<NodeView>, PluginApiError>;
    /// 文本：`deep=false` 自身 `text`；`deep=true` 含全部后代（`\n` 连接非空段落，
    /// 不用空格——空格会把段落焊成一行，§3.1）。Tier B 下 `deep=true` → `MT-7034`。
    fn text(&self, node_id: &str, deep: bool) -> Result<String, PluginApiError>;
    /// 计数：`kind=None` 为节点总数（宿主侧算，只回 `int`）。
    fn count(&self, kind: Option<&str>) -> Result<usize, PluginApiError>;
    /// 自身命中即返回自身，否则向上找第一个 `kind`；到根不命中返回 `None`。
    fn nearest(&self, node_id: &str, kind: &str) -> Result<Option<NodeView>, PluginApiError>;
    /// 文档摘要。
    fn info(&self) -> Result<DocInfo, PluginApiError>;

    // ── 遍历（3）──

    /// 遍历（前序/后序/扁平）。Tier B 下整方法 `MT-7034`（全树 = 逐节点跨界）。
    fn walk(
        &self,
        start: Option<&str>,
        kind: Option<&str>,
        order: WalkOrder,
    ) -> Result<Vec<NodeView>, PluginApiError>;
    /// 根→父的 id 列表（不含自身；根的 `path` 为 `[]`）。
    fn path(&self, node_id: &str) -> Result<Vec<String>, PluginApiError>;
    /// 兄弟序号路径（根处为 `[]`），用于稳定比较两处位置的先后。
    fn index_path(&self, node_id: &str) -> Result<Vec<usize>, PluginApiError>;

    // ── 写入（9）──

    /// 插入单个节点（`index` 是兄弟序号；v1 只允许 `index == len(children)` 追加，
    /// §3.14 的解禁条件见规格）。返回新 id。
    fn insert(
        &mut self,
        parent_id: &str,
        index: usize,
        spec: NodeSpec,
    ) -> Result<String, PluginApiError>;
    /// 原子批量插入（与入参同序返回 id；任一失败整批不落）。Tier B 下计入 128 节点预算。
    fn insert_many(
        &mut self,
        parent_id: &str,
        index: usize,
        specs: Vec<NodeSpec>,
    ) -> Result<Vec<String>, PluginApiError>;
    /// 改文本/属性（两者都可 `None`；都 `None` 是空操作且不产生 patch）。
    fn update(
        &mut self,
        node_id: &str,
        text: Option<&str>,
        props: Option<&BTreeMap<String, String>>,
    ) -> Result<(), PluginApiError>;
    /// 命令式属性写（AGENTS.md H4 点名的接口；v1 → `MT-7012`）。
    fn set_props(&mut self, node_id: &str, key: &str, value: &str) -> Result<(), PluginApiError>;
    /// 命令式属性删（v1 → `MT-7012`）。
    fn remove_props(&mut self, node_id: &str, keys: &[&str]) -> Result<(), PluginApiError>;
    /// 删除整棵子树（返回删除节点数含自身）；`cascade=false` 且有子 → `MT-7015`。
    fn delete(&mut self, node_id: &str, cascade: bool) -> Result<usize, PluginApiError>;
    /// 同文档内移动（`new_parent` 是自己或后代 → `MT-7016`；规格里叫 `doc.move`，
    /// `move` 是 Rust 关键字，这里叫 `move_node`）。
    fn move_node(
        &mut self,
        node_id: &str,
        new_parent_id: &str,
        index: usize,
    ) -> Result<(), PluginApiError>;
    /// 深/浅拷贝到同一父的下一个兄弟位置（子树内 id 全部重新分配）。返回新根 id。
    fn duplicate(&mut self, node_id: &str, deep: bool) -> Result<String, PluginApiError>;
    /// 在节点自身 `text` 里替换前 `count` 处（`count=0` = 全部），返回替换次数。
    fn replace_text(
        &mut self,
        node_id: &str,
        old: &str,
        new: &str,
        count: usize,
    ) -> Result<usize, PluginApiError>;

    // ── 事务 / 撤销（3）──

    /// 开一个**嵌套**事务（外层是宿主在钩子边界开的隐式事务；内层提交并入外层，
    /// 不产生额外 patch，§3.5 R1）。`label` 只由最外层采用。
    fn transaction(&mut self, label: Option<&str>) -> Result<(), PluginApiError>;
    /// 最近一次可撤销操作的标签（给 UI 显示"撤销 重编号"）。
    fn undo_label(&self) -> Result<Option<String>, PluginApiError>;
    /// 当前会话的可撤销步数（含插件桶）。
    fn history_depth(&self) -> Result<usize, PluginApiError>;
}

// ─────────────────────────────────────────────────────────────────────────────
// HostDocument：宿主侧的文档容器（唯一持有 Tree 的地方）
// ─────────────────────────────────────────────────────────────────────────────

/// 宿主侧文档容器：**唯一**持有 `Tree` 的公开类型（字段私有；插件拿不到）。
///
/// 它还持有撤销栈（T-065 的每插件分桶）与选区快照。插件从不直接拿到本类型：宿主
/// 用 [`HostDocument::api`] 借出一个 [`HostDocApi`] 句柄，句柄的公开签名里没有
/// 文档模型引用（H4）。
pub struct HostDocument {
    tree: Tree,
    undo: UndoStack,
    dirty: bool,
    path: Option<String>,
    selection: Option<SelectionState>,
    history_depth: usize,
    undo_label: Option<String>,
    id_seq: BTreeMap<String, u32>,
}

struct SelectionState {
    node_ids: Vec<String>,
    text: String,
}

impl HostDocument {
    /// 空文档（没有根：`root()` 会报 `MT-7010`，与 `doc_malformed` 同口径）。
    pub fn new() -> Self {
        Self {
            tree: Tree {
                nodes: Vec::new(),
                format_version: SUPPORTED_FORMAT,
            },
            undo: UndoStack::new(),
            dirty: false,
            path: None,
            selection: None,
            history_depth: 0,
            undo_label: None,
            id_seq: BTreeMap::new(),
        }
    }

    /// 从 `.mta` canonical 文本建文档（宿主打开文档的真实路径）。
    pub fn from_canonical(canonical: &str) -> Result<Self, PluginApiError> {
        let tree = Tree::from_canonical(canonical).map_err(|error| {
            PluginApiError::new(
                PluginApiCode::InvalidReference,
                format!("document: {error}"),
            )
        })?;
        let id_seq = Self::scan_id_seq(&tree);
        Ok(Self {
            tree,
            undo: UndoStack::new(),
            dirty: false,
            path: None,
            selection: None,
            history_depth: 0,
            undo_label: None,
            id_seq,
        })
    }

    /// 序列化回 canonical（测试与宿主保存用；也是"改了什么"的逐字节证据）。
    pub fn canonical(&self) -> String {
        self.tree.to_canonical()
    }

    /// 借出一个插件文档 API 句柄（一次句柄 = 一次钩子调用）。
    ///
    /// `plugin_id` 决定撤销桶（`PatchSource::Plugin`）与 T-065 的隔离；
    /// `grants` 是安装期授权的权限集合；`tier` 决定 Tier B 三档限制。
    pub fn api(&mut self, plugin_id: &str, grants: GrantSet, tier: Tier) -> HostDocApi<'_> {
        HostDocApi {
            doc: self,
            plugin_id: plugin_id.to_string(),
            grants,
            tier,
            transferred_nodes: Cell::new(0),
            readonly_hook: None,
            txn: None,
        }
    }

    /// 某个插件撤销桶的深度（T-065 的 `plugin_len`；测试与宿主 UI 用）。
    pub fn plugin_undo_depth(&self, plugin_id: &str) -> usize {
        self.undo.plugin_len(plugin_id)
    }

    /// 撤销某插件最近一步（弹出 patch 并应用）。返回被撤销的 patch 供宿主记录。
    pub fn undo_plugin(&mut self, plugin_id: &str) -> Option<Patch> {
        let patch = self.undo.undo_plugin(plugin_id)?;
        self.tree = apply_patch(&self.tree, &patch, Direction::Undo);
        self.dirty = true;
        self.history_depth = self.history_depth.saturating_sub(1);
        Some(patch)
    }

    fn scan_id_seq(tree: &Tree) -> BTreeMap<String, u32> {
        let mut seq: BTreeMap<String, u32> = BTreeMap::new();
        for node in &tree.nodes {
            if let Some((prefix, number)) = split_id(&node.id) {
                let entry = seq.entry(prefix.to_string()).or_insert(0);
                if number > *entry {
                    *entry = number;
                }
            }
        }
        seq
    }
}

impl Default for HostDocument {
    fn default() -> Self {
        Self::new()
    }
}

/// 拆 id 为 `(前缀, 数字)`；形状不是 `前缀-数字` 时返回 `None`（宿主原样保留未知形状）。
fn split_id(id: &str) -> Option<(&str, u32)> {
    let (prefix, number) = id.rsplit_once('-')?;
    if prefix.is_empty()
        || !prefix.bytes().all(|byte| byte.is_ascii_lowercase())
        || number.len() < 4
        || !number.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    number.parse::<u32>().ok().map(|n| (prefix, n))
}

/// 显式 id 形状：`^[a-z]+-[0-9]{4}$`（§3.3；5 位只用于宿主分配器溢出，不用于显式 id）。
fn is_explicit_id_shape(id: &str) -> bool {
    let Some((prefix, number)) = id.rsplit_once('-') else {
        return false;
    };
    !prefix.is_empty()
        && prefix.bytes().all(|byte| byte.is_ascii_lowercase())
        && number.len() == 4
        && number.bytes().all(|byte| byte.is_ascii_digit())
}

/// 新节点的中间形态（父节点用**相对下标**表示：相对本子树起点）。
struct NodeDraft {
    id: String,
    kind: String,
    text: String,
    unknown: bool,
    props: NodeProps,
    rel_parent: Option<usize>,
}

/// 一次事务的工作树（§3.3："宿主在事务开始时克隆一份工作树，读走工作树，
/// commit 时用 `Patch::from_diff(before, working)` 算一次 diff"）。
struct TxnState {
    original: Tree,
    working: Tree,
    label: Option<String>,
    depth: usize,
}

/// 插件文档 API 的宿主实现句柄（一次钩子调用一个）。
///
/// 内部借 `HostDocument`（因此 `Tree` 只在 impl 内部可达），公开签名只有 own 值。
pub struct HostDocApi<'a> {
    doc: &'a mut HostDocument,
    plugin_id: String,
    grants: GrantSet,
    tier: Tier,
    transferred_nodes: Cell<usize>,
    readonly_hook: Option<&'static str>,
    txn: Option<TxnState>,
}

// ── 内部助手：树访问 / 权限 / Tier B 预算 ──
impl<'a> HostDocApi<'a> {
    fn require(&self, permission: PluginPermission) -> Result<(), PluginApiError> {
        self.grants.check(permission)
    }

    fn require_read(&self) -> Result<(), PluginApiError> {
        self.require(PluginPermission::DocRead)
    }

    fn require_write(&self) -> Result<(), PluginApiError> {
        self.require(PluginPermission::DocRead)?;
        self.require(PluginPermission::DocWrite)?;
        if let Some(hook) = self.readonly_hook {
            return Err(PluginApiError::new(
                PluginApiCode::ReadOnlyHook,
                format!("hook={hook} state=READONLY"),
            ));
        }
        Ok(())
    }

    fn current_tree(&self) -> &Tree {
        match self.txn.as_ref() {
            Some(txn) => &txn.working,
            None => &self.doc.tree,
        }
    }

    fn begin_working(&mut self) {
        if self.txn.is_none() {
            let original = self.doc.tree.clone();
            let working = original.clone();
            self.txn = Some(TxnState {
                original,
                working,
                label: None,
                depth: 0,
            });
        }
    }

    fn working_mut(&mut self) -> Result<&mut Tree, PluginApiError> {
        self.begin_working();
        match self.txn.as_mut() {
            Some(txn) => Ok(&mut txn.working),
            None => Err(PluginApiError::new(
                PluginApiCode::InvalidReference,
                "internal: working tree unavailable",
            )),
        }
    }

    /// Tier B 的"机制性不可用"三种形态：整方法拒绝（§3.12 的"不可用"档）。
    fn deny_bulk(&self, method: &str) -> Result<(), PluginApiError> {
        if self.tier == Tier::A {
            return Ok(());
        }
        Err(PluginApiError::new(
            PluginApiCode::TierBBulk,
            format!(
                "{method}: Tier B 禁止把整篇文档搬进插件（plugin-spec §3.15.1；TIER_B_NODE_LIMIT={TIER_B_NODE_LIMIT}）"
            ),
        ))
    }

    /// Tier B 的"有条件"三方法：单钩子内累计搬入节点数超过 [`TIER_B_NODE_LIMIT`] 即拒绝。
    ///
    /// 计数器用 `Cell`：`children`/`siblings` 在规格里是**只读**方法（`&self`），但
    /// Tier B 的搬运预算按钩子累计（§3.15.1 口径 2），记账必须穿透 `&self`。
    fn charge_nodes(&self, count: usize, method: &str) -> Result<(), PluginApiError> {
        if self.tier == Tier::A {
            return Ok(());
        }
        let used = self.transferred_nodes.get();
        let total = used.saturating_add(count);
        if total > TIER_B_NODE_LIMIT {
            return Err(PluginApiError::new(
                PluginApiCode::TierBBulk,
                format!(
                    "{method}: 本钩子已搬入 {used} 个节点 + 本次 {count} > TIER_B_NODE_LIMIT={TIER_B_NODE_LIMIT}（plugin-spec §3.15.1 口径 2：预算按钩子累计）"
                ),
            ));
        }
        self.transferred_nodes.set(total);
        Ok(())
    }

    /// 搬运预算的剩余额度（宿主 UI 与测试可观测；不改计数器）。
    pub fn remaining_node_budget(&self) -> usize {
        if self.tier == Tier::A {
            usize::MAX
        } else {
            TIER_B_NODE_LIMIT.saturating_sub(self.transferred_nodes.get())
        }
    }

    fn taken_ids(&self) -> BTreeSet<String> {
        self.current_tree()
            .nodes
            .iter()
            .map(|node| node.id.clone())
            .collect()
    }
}

// ── 内部助手：纯树操作（`Tree` 引用只出现在 impl 内部）──
impl HostDocApi<'_> {
    pub(crate) fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    pub(crate) fn capability_get_props(
        &self,
        node_id: &str,
    ) -> Result<Option<BTreeMap<String, String>>, PluginApiError> {
        self.require_read()?;
        // Mirror the documented v1 NodeView projection, not the engine's private styling fields.
        Ok(Self::find_index(self.current_tree(), node_id).map(|_| BTreeMap::new()))
    }

    pub(crate) fn capability_get(&self, node_id: &str) -> Result<Option<NodeView>, PluginApiError> {
        self.require_read()?;
        let tree = self.current_tree();
        let index = Self::find_index(tree, node_id);
        self.charge_nodes(usize::from(index.is_some()), "doc.get_node")?;
        Ok(index.map(|index| Self::view_of(tree, index)))
    }

    pub(crate) fn capability_text(
        &self,
        node_id: &str,
        deep: bool,
    ) -> Result<String, PluginApiError> {
        self.require_read()?;
        let tree = self.current_tree();
        let Some(index) = Self::find_index(tree, node_id) else {
            return Ok(String::new());
        };
        if deep {
            let indices = Self::subtree_preorder(tree, index);
            self.charge_nodes(indices.len(), "doc.get_text")?;
            Ok(Self::join_text(tree, indices))
        } else {
            self.charge_nodes(1, "doc.get_text")?;
            Ok(tree.nodes[index].text.clone())
        }
    }

    pub(crate) fn capability_selection(&self) -> Result<Option<Selection>, PluginApiError> {
        self.require_read()?;
        if let Some(selection) = self.doc.selection.as_ref() {
            self.charge_nodes(selection.node_ids.len(), "doc.selection")?;
        }
        self.selection()
    }

    pub(crate) fn capability_walk(
        &self,
        start: Option<&str>,
        kind: Option<&str>,
        order: WalkOrder,
    ) -> Result<Vec<NodeView>, PluginApiError> {
        self.require_read()?;
        let indices = self.walk_indices(start, kind, order);
        self.charge_nodes(indices.len(), "doc.walk")?;
        let tree = self.current_tree();
        Ok(indices
            .into_iter()
            .map(|index| Self::view_of(tree, index))
            .collect())
    }

    fn walk_indices(
        &self,
        start: Option<&str>,
        kind: Option<&str>,
        order: WalkOrder,
    ) -> Vec<usize> {
        let tree = self.current_tree();
        let roots: Vec<usize> = match start {
            Some(node_id) => Self::find_index(tree, node_id).into_iter().collect(),
            None => tree
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, node)| node.parent.is_none())
                .map(|(index, _)| index)
                .collect(),
        };
        let mut indices: Vec<usize> = roots
            .into_iter()
            .flat_map(|root| match order {
                WalkOrder::Post => Self::subtree_postorder(tree, root),
                WalkOrder::Pre | WalkOrder::Flat => Self::subtree_preorder(tree, root),
            })
            .filter(|&index| kind.is_none_or(|expected| tree.nodes[index].kind == expected))
            .collect();
        if order == WalkOrder::Flat {
            indices.sort_unstable();
            indices.dedup();
        }
        indices
    }

    fn view_of(tree: &Tree, index: usize) -> NodeView {
        let node = &tree.nodes[index];
        NodeView {
            id: node.id.clone(),
            kind: node.kind.clone(),
            text: node.text.clone(),
            parent: node
                .parent
                .and_then(|parent| tree.nodes.get(parent))
                .map(|parent| parent.id.clone()),
            index: Self::sibling_index(tree, index),
            unknown: node.unknown,
            // §3.13 的 v1 降级：属性通道未裁决，恒为空映射。
            props: BTreeMap::new(),
        }
    }

    fn sibling_index(tree: &Tree, index: usize) -> usize {
        let node = &tree.nodes[index];
        match node.parent {
            None => 0,
            Some(parent) => Self::child_indices(tree, parent)
                .iter()
                .position(|candidate| *candidate == index)
                .unwrap_or(0),
        }
    }

    fn find_index(tree: &Tree, node_id: &str) -> Option<usize> {
        tree.nodes.iter().position(|node| node.id == node_id)
    }

    fn child_indices(tree: &Tree, parent: usize) -> Vec<usize> {
        tree.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.parent == Some(parent))
            .map(|(index, _)| index)
            .collect()
    }

    fn child_count(tree: &Tree, parent: usize) -> usize {
        Self::child_indices(tree, parent).len()
    }

    fn subtree_preorder(tree: &Tree, root: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(index) = stack.pop() {
            out.push(index);
            let mut children = Self::child_indices(tree, index);
            children.reverse();
            stack.extend(children);
        }
        out
    }

    fn subtree_postorder(tree: &Tree, root: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![(root, false)];
        while let Some((index, visited)) = stack.pop() {
            if visited {
                out.push(index);
                continue;
            }
            stack.push((index, true));
            for child in Self::child_indices(tree, index).into_iter().rev() {
                stack.push((child, false));
            }
        }
        out
    }

    /// `deep=true` 的文本：自身 + 全部后代的非空 `text`，按文档顺序用 `\n` 连接。
    fn depth_text(tree: &Tree, root: usize) -> String {
        Self::join_text(tree, Self::subtree_preorder(tree, root))
    }

    fn join_text(tree: &Tree, indices: Vec<usize>) -> String {
        indices
            .into_iter()
            .map(|index| tree.nodes[index].text.as_str())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn is_descendant(tree: &Tree, candidate: usize, ancestor: usize) -> bool {
        let mut current = tree.nodes.get(candidate).and_then(|node| node.parent);
        let mut guard = 0usize;
        while let Some(index) = current {
            if index == ancestor {
                return true;
            }
            guard += 1;
            if guard > tree.nodes.len() {
                // 坏树（环）保护：不 panic、不死循环。
                return false;
            }
            current = tree.nodes.get(index).and_then(|node| node.parent);
        }
        false
    }

    fn root_index(tree: &Tree) -> Result<usize, PluginApiError> {
        let mut found: Option<usize> = None;
        for (index, node) in tree.nodes.iter().enumerate() {
            if node.parent.is_none() && node.kind == "Document" {
                if found.is_some() {
                    return Err(PluginApiError::new(
                        PluginApiCode::InvalidReference,
                        "doc_malformed: 多个 kind=Document 的根节点",
                    ));
                }
                found = Some(index);
            }
        }
        found.ok_or_else(|| {
            PluginApiError::new(
                PluginApiCode::InvalidReference,
                "doc_malformed: 文档没有 kind=Document 的根节点（MT-7010）",
            )
        })
    }

    /// kind 前缀表（与 `bench/` 语料一致；未登记的 kind 取小写前 3 个字母，§3.3 规则 1）。
    fn prefix_for(kind: &str) -> &'static str {
        match kind {
            "Document" => "doc",
            "Section" => "sec",
            "Chapter" => "ch",
            "Heading" => "h",
            "Paragraph" => "par",
            "Exercise" => "ex",
            "Answer" => "ans",
            "Table" => "tab",
            "TableRow" => "trow",
            "TableCell" => "tcell",
            "TableList" => "tlst",
            "ReferenceList" => "refl",
            "TOC" => "toc",
            _ => "nd",
        }
    }

    /// 分配一个 `前缀-4位序号`（用尽 4 位扩到 5 位，不回退）。
    fn alloc_id(
        kind: &str,
        counters: &mut BTreeMap<String, u32>,
        taken: &mut BTreeSet<String>,
    ) -> Result<String, PluginApiError> {
        let prefix = Self::prefix_for(kind);
        let entry = counters.entry(prefix.to_string()).or_insert(0);
        let mut attempts = 0usize;
        loop {
            *entry = entry.saturating_add(1);
            let number = *entry;
            let id = if number >= 10_000 {
                format!("{prefix}-{number:05}")
            } else {
                format!("{prefix}-{number:04}")
            };
            if !taken.contains(&id) {
                return Ok(id);
            }
            attempts += 1;
            if attempts > taken.len() {
                return Err(PluginApiError::new(
                    PluginApiCode::DuplicateId,
                    format!("无法为 kind={kind} 分配唯一的 id（已尝试 {attempts} 次）"),
                ));
            }
        }
    }

    fn invalid_node(node_id: &str) -> PluginApiError {
        PluginApiError::new(
            PluginApiCode::InvalidReference,
            format!("no_such_node: {node_id}"),
        )
    }

    fn props_absent(caller: &str) -> PluginApiError {
        PluginApiError::new(
            PluginApiCode::PropsChannelAbsent,
            format!(
                "{caller}: props_channel_absent —— v1 的属性通道未落地（P1 / S-08 之前按 plugin-spec §3.13 降级）"
            ),
        )
    }

    fn index_out_of_range(index: usize, limit: usize) -> PluginApiError {
        PluginApiError::new(
            PluginApiCode::IndexOutOfRange,
            format!("index_out_of_range: {index} (limit={limit})"),
        )
    }

    fn validate_spec(spec: &NodeSpec) -> Result<(), PluginApiError> {
        if !spec.props.is_empty() {
            return Err(Self::props_absent("NodeSpec.props"));
        }
        for child in &spec.children {
            Self::validate_spec(child)?;
        }
        Ok(())
    }

    fn spec_node_count(spec: &NodeSpec) -> usize {
        1 + spec
            .children
            .iter()
            .map(Self::spec_node_count)
            .sum::<usize>()
    }

    fn prepare_subtree(
        spec: &NodeSpec,
        counters: &mut BTreeMap<String, u32>,
        taken: &mut BTreeSet<String>,
    ) -> Result<(Vec<NodeDraft>, String), PluginApiError> {
        let mut drafts = Vec::new();
        let root_id = Self::prepare_node(spec, None, counters, taken, &mut drafts)?;
        Ok((drafts, root_id))
    }

    fn prepare_node(
        spec: &NodeSpec,
        rel_parent: Option<usize>,
        counters: &mut BTreeMap<String, u32>,
        taken: &mut BTreeSet<String>,
        drafts: &mut Vec<NodeDraft>,
    ) -> Result<String, PluginApiError> {
        let id = match spec.id.as_deref() {
            Some(explicit) => {
                if !is_explicit_id_shape(explicit) {
                    return Err(PluginApiError::new(
                        PluginApiCode::DuplicateId,
                        format!("id `{explicit}` 不符合 ^[a-z]+-[0-9]{{4}}$（MT-7013）"),
                    ));
                }
                if taken.contains(explicit) {
                    return Err(PluginApiError::new(
                        PluginApiCode::DuplicateId,
                        format!("duplicate_id: {explicit} 已存在（MT-7013）"),
                    ));
                }
                explicit.to_string()
            }
            None => Self::alloc_id(&spec.kind, counters, taken)?,
        };
        if !taken.insert(id.clone()) {
            return Err(PluginApiError::new(
                PluginApiCode::DuplicateId,
                format!("duplicate_id: {id}（同一批 NodeSpec 内重复）"),
            ));
        }
        let offset = drafts.len();
        drafts.push(NodeDraft {
            id: id.clone(),
            kind: spec.kind.clone(),
            text: spec.text.clone(),
            unknown: false,
            // 插件侧属性通道未落地（§3.13），新节点一律默认块级属性。
            props: NodeProps::default(),
            rel_parent,
        });
        for child in &spec.children {
            Self::prepare_node(child, Some(offset), counters, taken, drafts)?;
        }
        Ok(id)
    }

    /// 把子树插到扁平数组的 `position`（文档顺序 = 前序；父相对下标换成绝对下标）。
    fn splice_subtree(tree: &mut Tree, position: usize, drafts: Vec<NodeDraft>, parent: usize) {
        let inserted = drafts.len();
        let position = position.min(tree.nodes.len());
        let mut nodes: Vec<Node> = Vec::with_capacity(inserted);
        for draft in drafts {
            let parent_abs = match draft.rel_parent {
                None => Some(parent),
                Some(rel) => Some(position + rel),
            };
            nodes.push(Node {
                id: draft.id,
                kind: draft.kind,
                parent: parent_abs,
                unknown: draft.unknown,
                text: draft.text,
                props: draft.props,
            });
        }
        for node in tree.nodes.iter_mut().skip(position) {
            if let Some(current) = node.parent {
                if current >= position {
                    node.parent = Some(current + inserted);
                }
            }
        }
        tree.nodes.splice(position..position, nodes);
    }

    /// 父节点子树末尾之后的位置（= 追加一个子节点的插入点，保持文档前序）。
    fn append_position(tree: &Tree, parent: usize) -> usize {
        Self::subtree_preorder(tree, parent)
            .last()
            .map_or(parent, |last| *last)
            + 1
    }

    /// 摘出一棵子树（返回到中间形态），并删除原节点。
    fn extract_subtree(tree: &mut Tree, root: usize) -> Vec<NodeDraft> {
        let indices = Self::subtree_preorder(tree, root);
        let positions: BTreeMap<usize, usize> = indices
            .iter()
            .enumerate()
            .map(|(rel, old)| (*old, rel))
            .collect();
        let mut drafts = Vec::with_capacity(indices.len());
        for (rel, old) in indices.iter().enumerate() {
            let node = &tree.nodes[*old];
            let rel_parent = if rel == 0 {
                None
            } else {
                Some(
                    node.parent
                        .and_then(|parent| positions.get(&parent).copied())
                        .unwrap_or(0),
                )
            };
            drafts.push(NodeDraft {
                id: node.id.clone(),
                kind: node.kind.clone(),
                text: node.text.clone(),
                unknown: node.unknown,
                props: node.props,
                rel_parent,
            });
        }
        Self::remove_indices(tree, &indices);
        drafts
    }

    /// 删除给定扁平下标的节点并重映射剩余节点的父下标；返回删除数。
    fn remove_indices(tree: &mut Tree, victims: &[usize]) -> usize {
        let mut victim_set = BTreeSet::new();
        for index in victims {
            victim_set.insert(*index);
        }
        let mut old_to_new: BTreeMap<usize, usize> = BTreeMap::new();
        let mut kept: Vec<Node> = Vec::with_capacity(tree.nodes.len());
        for (old, node) in tree.nodes.iter().enumerate() {
            if victim_set.contains(&old) {
                continue;
            }
            old_to_new.insert(old, kept.len());
            kept.push(node.clone());
        }
        for node in &mut kept {
            if let Some(parent) = node.parent {
                if let Some(new_parent) = old_to_new.get(&parent) {
                    node.parent = Some(*new_parent);
                }
            }
        }
        tree.nodes = kept;
        victim_set.len()
    }
}

// ── HostDocApi 的宿主侧事务/选区入口（不在 27 个 doc.* 里）──
impl HostDocApi<'_> {
    /// 提交本次钩子的事务：一次 `Patch`（`PatchSource::Plugin(plugin_id)`）。
    ///
    /// - 没有改动 → `Ok(None)`（**不产生 patch**，避免污染撤销栈）；
    /// - patch 超 [`MAX_PLUGIN_PATCH_BYTES`] → `MT-7018` 并丢弃工作树（回滚）；
    /// - 否则压入该插件的撤销桶（T-065），`Tree` 换成工作树。
    pub fn commit(&mut self) -> Result<Option<Patch>, PluginApiError> {
        let Some(txn) = self.txn.take() else {
            return Ok(None);
        };
        let label = txn.label.clone();
        let patch = Patch::from_diff(
            &txn.original,
            &txn.working,
            PatchSource::Plugin(self.plugin_id.clone()),
            0,
        );
        if patch.edits.is_empty() {
            return Ok(None);
        }
        if patch.bytes() > MAX_PLUGIN_PATCH_BYTES {
            return Err(PluginApiError::new(
                PluginApiCode::PatchTooLarge,
                format!(
                    "patch_too_large: {} B > MAX_PLUGIN_PATCH_BYTES={MAX_PLUGIN_PATCH_BYTES}（plugin-spec §3.5 R5），事务已回滚",
                    patch.bytes()
                ),
            ));
        }
        self.doc.tree = txn.working;
        self.doc.undo.push(patch.clone());
        self.doc.dirty = true;
        self.doc.history_depth = self.doc.history_depth.saturating_add(1);
        self.doc.undo_label = label;
        Ok(Some(patch))
    }

    /// 丢弃本事务的全部改动（工作树直接扔掉；宿主 `Tree` 逐字段不变）。
    /// 返回是否真的丢弃了一个未提交事务。
    pub fn rollback(&mut self) -> bool {
        self.txn.take().is_some()
    }

    /// 只读钩子的守卫：`hook` 是钩子名（写操作会得到 `MT-7017`，detail 带钩子名）。
    ///
    /// `plugin-spec.md` §4.1：`after_layout` / `on_document_change` 等是 S1 状态，
    /// 任何写调用 → `MT-7017 readonly_hook`。
    pub fn enter_readonly_hook(&mut self, hook: &'static str) {
        self.readonly_hook = Some(hook);
    }

    /// 读当前选区（`ctx.selection`；无 GUI / 无选区时为 `None`）。需要 `doc.read`。
    pub fn selection(&self) -> Result<Option<Selection>, PluginApiError> {
        self.require_read()?;
        Ok(self.doc.selection.as_ref().map(|state| Selection {
            node_ids: state.node_ids.clone(),
            text: state.text.clone(),
        }))
    }

    /// 写当前选区（`ui.selection` 权限；`doc.read` 是读选区的权限）。
    ///
    /// 只做**块级**选区：`node_ids` 必须都存在（否则 `MT-7010`），不接收字符偏移
    /// （字符偏移是 layout 层的簇下标，插件拿它一定会错位，§3.4）。
    pub fn set_selection(&mut self, node_ids: &[&str], text: &str) -> Result<(), PluginApiError> {
        self.require(PluginPermission::UiSelection)?;
        {
            let tree = self.current_tree();
            for node_id in node_ids {
                if Self::find_index(tree, node_id).is_none() {
                    return Err(Self::invalid_node(node_id));
                }
            }
        }
        self.doc.selection = Some(SelectionState {
            node_ids: node_ids.iter().map(|id| (*id).to_string()).collect(),
            text: text.to_string(),
        });
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// DocumentApi 的宿主实现（27 个方法）
// ─────────────────────────────────────────────────────────────────────────────

impl DocumentApi for HostDocApi<'_> {
    // ── 只读查询（12）──

    fn root(&self) -> Result<NodeView, PluginApiError> {
        self.require_read()?;
        let tree = self.current_tree();
        let index = Self::root_index(tree)?;
        Ok(Self::view_of(tree, index))
    }

    fn get(&self, node_id: &str) -> Result<Option<NodeView>, PluginApiError> {
        self.require_read()?;
        let tree = self.current_tree();
        Ok(Self::find_index(tree, node_id).map(|index| Self::view_of(tree, index)))
    }

    fn exists(&self, node_id: &str) -> Result<bool, PluginApiError> {
        self.require_read()?;
        Ok(Self::find_index(self.current_tree(), node_id).is_some())
    }

    fn select(&self, filter: SelectFilter<'_>) -> Result<Vec<NodeView>, PluginApiError> {
        self.require_read()?;
        self.deny_bulk("doc.select")?;
        if filter.props.is_some() {
            return Err(Self::props_absent("doc.select(props=...)"));
        }
        let tree = self.current_tree();
        if let Some(id) = filter.id {
            return Ok(Self::find_index(tree, id)
                .map(|index| vec![Self::view_of(tree, index)])
                .unwrap_or_default());
        }
        let within: Option<BTreeSet<usize>> = match filter.within {
            Some(id) => match Self::find_index(tree, id) {
                Some(index) => Some(Self::subtree_preorder(tree, index).into_iter().collect()),
                None => return Ok(Vec::new()),
            },
            None => None,
        };
        let mut out = Vec::new();
        for index in 0..tree.nodes.len() {
            if let Some(set) = within.as_ref() {
                if !set.contains(&index) {
                    continue;
                }
            }
            if let Some(kinds) = filter.kind {
                if !kinds.iter().any(|kind| *kind == tree.nodes[index].kind) {
                    continue;
                }
            }
            out.push(Self::view_of(tree, index));
            if filter.limit.is_some_and(|limit| out.len() >= limit) {
                break;
            }
        }
        Ok(out)
    }

    fn children(
        &self,
        parent_id: &str,
        kind: Option<&str>,
    ) -> Result<Vec<NodeView>, PluginApiError> {
        self.require_read()?;
        let tree = self.current_tree();
        let Some(parent) = Self::find_index(tree, parent_id) else {
            return Ok(Vec::new());
        };
        let mut indices = Self::child_indices(tree, parent);
        indices.retain(|&index| kind.is_none_or(|expected| tree.nodes[index].kind == expected));
        self.charge_nodes(indices.len(), "doc.children")?;
        Ok(indices
            .into_iter()
            .map(|index| Self::view_of(tree, index))
            .collect())
    }

    fn parent(&self, node_id: &str) -> Result<Option<NodeView>, PluginApiError> {
        self.require_read()?;
        let tree = self.current_tree();
        let Some(index) = Self::find_index(tree, node_id) else {
            return Ok(None);
        };
        Ok(tree.nodes[index]
            .parent
            .map(|parent| Self::view_of(tree, parent)))
    }

    fn ancestors(&self, node_id: &str) -> Result<Vec<NodeView>, PluginApiError> {
        self.require_read()?;
        let tree = self.current_tree();
        let mut out = Vec::new();
        let mut current =
            Self::find_index(tree, node_id).and_then(|index| tree.nodes[index].parent);
        while let Some(index) = current {
            out.push(Self::view_of(tree, index));
            current = tree.nodes[index].parent;
        }
        Ok(out)
    }

    fn siblings(&self, node_id: &str, include_self: bool) -> Result<Vec<NodeView>, PluginApiError> {
        self.require_read()?;
        let views: Vec<NodeView> = {
            let tree = self.current_tree();
            let Some(index) = Self::find_index(tree, node_id) else {
                return Ok(Vec::new());
            };
            let Some(parent) = tree.nodes[index].parent else {
                return Ok(Vec::new());
            };
            Self::child_indices(tree, parent)
                .into_iter()
                .filter(|sibling| include_self || *sibling != index)
                .map(|sibling| Self::view_of(tree, sibling))
                .collect()
        };
        self.charge_nodes(views.len(), "doc.siblings")?;
        Ok(views)
    }

    fn text(&self, node_id: &str, deep: bool) -> Result<String, PluginApiError> {
        self.require_read()?;
        if deep {
            self.deny_bulk("doc.text(deep=true)")?;
        }
        let tree = self.current_tree();
        let Some(index) = Self::find_index(tree, node_id) else {
            return Ok(String::new());
        };
        if deep {
            Ok(Self::depth_text(tree, index))
        } else {
            Ok(tree.nodes[index].text.clone())
        }
    }

    fn count(&self, kind: Option<&str>) -> Result<usize, PluginApiError> {
        self.require_read()?;
        let tree = self.current_tree();
        Ok(match kind {
            Some(expected) => tree
                .nodes
                .iter()
                .filter(|node| node.kind == expected)
                .count(),
            None => tree.nodes.len(),
        })
    }

    fn nearest(&self, node_id: &str, kind: &str) -> Result<Option<NodeView>, PluginApiError> {
        self.require_read()?;
        let tree = self.current_tree();
        let mut current = Self::find_index(tree, node_id);
        while let Some(index) = current {
            if tree.nodes[index].kind == kind {
                return Ok(Some(Self::view_of(tree, index)));
            }
            current = tree.nodes[index].parent;
        }
        Ok(None)
    }

    fn info(&self) -> Result<DocInfo, PluginApiError> {
        self.require_read()?;
        let tree = self.current_tree();
        Ok(DocInfo {
            format_version: tree.format_version,
            node_count: tree.nodes.len(),
            path: self.doc.path.clone(),
            dirty: self.doc.dirty,
            // §3.13：v1 不含 "doc.props"；也没有其它"本版本可能做不到"的已登记能力项。
            capabilities: BTreeSet::new(),
        })
    }

    // ── 遍历（3）──

    fn walk(
        &self,
        start: Option<&str>,
        kind: Option<&str>,
        order: WalkOrder,
    ) -> Result<Vec<NodeView>, PluginApiError> {
        self.require_read()?;
        self.deny_bulk("doc.walk")?;
        let tree = self.current_tree();
        Ok(self
            .walk_indices(start, kind, order)
            .into_iter()
            .map(|index| Self::view_of(tree, index))
            .collect())
    }

    fn path(&self, node_id: &str) -> Result<Vec<String>, PluginApiError> {
        self.require_read()?;
        let tree = self.current_tree();
        let mut out = Vec::new();
        let mut current =
            Self::find_index(tree, node_id).and_then(|index| tree.nodes[index].parent);
        while let Some(index) = current {
            out.push(tree.nodes[index].id.clone());
            current = tree.nodes[index].parent;
        }
        out.reverse();
        Ok(out)
    }

    fn index_path(&self, node_id: &str) -> Result<Vec<usize>, PluginApiError> {
        self.require_read()?;
        let tree = self.current_tree();
        let mut out = Vec::new();
        let mut current = Self::find_index(tree, node_id);
        let mut guard = 0usize;
        while let Some(index) = current {
            guard += 1;
            if guard > tree.nodes.len() {
                // 坏树（环）保护：不 panic、不死循环。
                return Err(PluginApiError::new(
                    PluginApiCode::InvalidReference,
                    "doc_malformed: index_path 遇到环",
                ));
            }
            // 根节点不贡献序号：`index_path(root()) == []`（§3.2）。
            let Some(parent) = tree.nodes[index].parent else {
                break;
            };
            out.push(Self::sibling_index(tree, index));
            current = Some(parent);
        }
        out.reverse();
        Ok(out)
    }

    // ── 写入（9）──

    fn insert(
        &mut self,
        parent_id: &str,
        index: usize,
        spec: NodeSpec,
    ) -> Result<String, PluginApiError> {
        self.require_write()?;
        Self::validate_spec(&spec)?;
        let parent = {
            let tree = self.current_tree();
            Self::find_index(tree, parent_id).ok_or_else(|| {
                PluginApiError::new(
                    PluginApiCode::InvalidReference,
                    format!("no_such_parent: {parent_id}"),
                )
            })?
        };
        let children = Self::child_count(self.current_tree(), parent);
        if index != children {
            return Err(Self::index_out_of_range(index, children));
        }
        let mut counters = self.doc.id_seq.clone();
        let mut taken = self.taken_ids();
        let (drafts, root_id) = Self::prepare_subtree(&spec, &mut counters, &mut taken)?;
        let position = {
            let tree = self.current_tree();
            Self::append_position(tree, parent)
        };
        let tree = self.working_mut()?;
        Self::splice_subtree(tree, position, drafts, parent);
        self.doc.id_seq = counters;
        Ok(root_id)
    }

    fn insert_many(
        &mut self,
        parent_id: &str,
        index: usize,
        specs: Vec<NodeSpec>,
    ) -> Result<Vec<String>, PluginApiError> {
        self.require_write()?;
        for spec in &specs {
            Self::validate_spec(spec)?;
        }
        let parent = {
            let tree = self.current_tree();
            Self::find_index(tree, parent_id).ok_or_else(|| {
                PluginApiError::new(
                    PluginApiCode::InvalidReference,
                    format!("no_such_parent: {parent_id}"),
                )
            })?
        };
        let children = Self::child_count(self.current_tree(), parent);
        if index != children {
            return Err(Self::index_out_of_range(index, children));
        }
        let total: usize = specs.iter().map(Self::spec_node_count).sum();
        self.charge_nodes(total, "doc.insert_many")?;
        let mut counters = self.doc.id_seq.clone();
        let mut taken = self.taken_ids();
        let mut prepared = Vec::with_capacity(specs.len());
        for spec in &specs {
            prepared.push(Self::prepare_subtree(spec, &mut counters, &mut taken)?);
        }
        let mut position = {
            let tree = self.current_tree();
            Self::append_position(tree, parent)
        };
        let mut ids = Vec::with_capacity(prepared.len());
        {
            let tree = self.working_mut()?;
            for (drafts, root_id) in prepared {
                let inserted = drafts.len();
                Self::splice_subtree(tree, position, drafts, parent);
                position += inserted;
                ids.push(root_id);
            }
        }
        self.doc.id_seq = counters;
        Ok(ids)
    }

    fn update(
        &mut self,
        node_id: &str,
        text: Option<&str>,
        props: Option<&BTreeMap<String, String>>,
    ) -> Result<(), PluginApiError> {
        self.require_write()?;
        let index = {
            let tree = self.current_tree();
            Self::find_index(tree, node_id).ok_or_else(|| Self::invalid_node(node_id))?
        };
        if text.is_none() && props.is_none() {
            return Ok(());
        }
        if props.is_some() {
            return Err(Self::props_absent("doc.update(props=...)"));
        }
        if let Some(new_text) = text {
            let tree = self.working_mut()?;
            tree.nodes[index].text = new_text.to_string();
        }
        Ok(())
    }

    fn set_props(&mut self, node_id: &str, key: &str, value: &str) -> Result<(), PluginApiError> {
        self.require_write()?;
        {
            let tree = self.current_tree();
            if Self::find_index(tree, node_id).is_none() {
                return Err(Self::invalid_node(node_id));
            }
        }
        Err(PluginApiError::new(
            PluginApiCode::PropsChannelAbsent,
            format!(
                "doc.set_props({key}={value}): props_channel_absent —— v1 的属性通道未落地（plugin-spec §3.13）"
            ),
        ))
    }

    fn remove_props(&mut self, node_id: &str, keys: &[&str]) -> Result<(), PluginApiError> {
        self.require_write()?;
        {
            let tree = self.current_tree();
            if Self::find_index(tree, node_id).is_none() {
                return Err(Self::invalid_node(node_id));
            }
        }
        Err(PluginApiError::new(
            PluginApiCode::PropsChannelAbsent,
            format!(
                "doc.remove_props({} 个键): props_channel_absent —— v1 的属性通道未落地（plugin-spec §3.13）",
                keys.len()
            ),
        ))
    }

    fn delete(&mut self, node_id: &str, cascade: bool) -> Result<usize, PluginApiError> {
        self.require_write()?;
        let (index, has_children) = {
            let tree = self.current_tree();
            let index =
                Self::find_index(tree, node_id).ok_or_else(|| Self::invalid_node(node_id))?;
            if tree.nodes[index].parent.is_none() {
                return Err(PluginApiError::new(
                    PluginApiCode::InvalidReference,
                    format!("不能删除根节点: {node_id}"),
                ));
            }
            (index, !Self::child_indices(tree, index).is_empty())
        };
        if !cascade && has_children {
            return Err(PluginApiError::new(
                PluginApiCode::HasChildren,
                format!("has_children: {node_id}（cascade=false 时拒绝删父留孤儿子）"),
            ));
        }
        let tree = self.working_mut()?;
        let victims = Self::subtree_preorder(tree, index);
        Ok(Self::remove_indices(tree, &victims))
    }

    fn move_node(
        &mut self,
        node_id: &str,
        new_parent_id: &str,
        index: usize,
    ) -> Result<(), PluginApiError> {
        self.require_write()?;
        let (node_index, children_after) = {
            let tree = self.current_tree();
            let node_index =
                Self::find_index(tree, node_id).ok_or_else(|| Self::invalid_node(node_id))?;
            let new_parent = Self::find_index(tree, new_parent_id)
                .ok_or_else(|| Self::invalid_node(new_parent_id))?;
            if tree.nodes[node_index].parent.is_none() {
                return Err(PluginApiError::new(
                    PluginApiCode::InvalidReference,
                    format!("不能移动根节点: {node_id}"),
                ));
            }
            if new_parent == node_index || Self::is_descendant(tree, new_parent, node_index) {
                return Err(PluginApiError::new(
                    PluginApiCode::Cycle,
                    format!("cycle: {node_id} → {new_parent_id}（目标是自己的后代）"),
                ));
            }
            let removed_direct_child =
                usize::from(tree.nodes[node_index].parent == Some(new_parent));
            (
                node_index,
                Self::child_count(tree, new_parent).saturating_sub(removed_direct_child),
            )
        };
        if index > children_after {
            return Err(Self::index_out_of_range(index, children_after));
        }
        let tree = self.working_mut()?;
        let drafts = Self::extract_subtree(tree, node_index);
        let new_parent = Self::find_index(tree, new_parent_id)
            .ok_or_else(|| Self::invalid_node(new_parent_id))?;
        let children = Self::child_indices(tree, new_parent);
        let position = if index >= children.len() {
            Self::append_position(tree, new_parent)
        } else {
            children[index]
        };
        Self::splice_subtree(tree, position, drafts, new_parent);
        Ok(())
    }

    fn duplicate(&mut self, node_id: &str, deep: bool) -> Result<String, PluginApiError> {
        self.require_write()?;
        let index = {
            let tree = self.current_tree();
            Self::find_index(tree, node_id).ok_or_else(|| Self::invalid_node(node_id))?
        };
        let parent = {
            let tree = self.current_tree();
            tree.nodes[index].parent.ok_or_else(|| {
                PluginApiError::new(
                    PluginApiCode::InvalidReference,
                    format!("不能复制根节点: {node_id}"),
                )
            })?
        };
        let mut counters = self.doc.id_seq.clone();
        let mut taken = self.taken_ids();
        let (drafts, new_root, position) = {
            let tree = self.current_tree();
            let subtree: Vec<usize> = if deep {
                Self::subtree_preorder(tree, index)
            } else {
                vec![index]
            };
            let positions: BTreeMap<usize, usize> = subtree
                .iter()
                .enumerate()
                .map(|(offset, old)| (*old, offset))
                .collect();
            let mut drafts = Vec::with_capacity(subtree.len());
            let mut new_root = String::new();
            for (offset, old) in subtree.iter().enumerate() {
                let node = &tree.nodes[*old];
                let new_id = Self::alloc_id(&node.kind, &mut counters, &mut taken)?;
                if offset == 0 {
                    new_root = new_id.clone();
                }
                let rel_parent = if offset == 0 {
                    None
                } else {
                    Some(
                        node.parent
                            .and_then(|parent_index| positions.get(&parent_index).copied())
                            .unwrap_or(0),
                    )
                };
                drafts.push(NodeDraft {
                    id: new_id,
                    kind: node.kind.clone(),
                    text: node.text.clone(),
                    unknown: node.unknown,
                    // `duplicate` 是宿主侧深拷贝：v4 块级属性不是插件面属性通道，
                    // 但宿主复制节点时**必须**一起带走（否则是静默数据丢失）。
                    props: node.props,
                    rel_parent,
                });
            }
            let position = Self::subtree_preorder(tree, index)
                .last()
                .map_or(index, |last| *last)
                + 1;
            (drafts, new_root, position)
        };
        let tree = self.working_mut()?;
        Self::splice_subtree(tree, position, drafts, parent);
        self.doc.id_seq = counters;
        Ok(new_root)
    }

    fn replace_text(
        &mut self,
        node_id: &str,
        old: &str,
        new: &str,
        count: usize,
    ) -> Result<usize, PluginApiError> {
        self.require_write()?;
        if old.is_empty() {
            return Err(PluginApiError::new(
                PluginApiCode::IndexOutOfRange,
                "replace_text: old 不能为空串",
            ));
        }
        let (index, current_text) = {
            let tree = self.current_tree();
            let index =
                Self::find_index(tree, node_id).ok_or_else(|| Self::invalid_node(node_id))?;
            (index, tree.nodes[index].text.clone())
        };
        let hits = current_text.matches(old).count();
        if hits == 0 {
            return Ok(0);
        }
        let (replaced, next_text) = if count == 0 {
            (hits, current_text.replace(old, new))
        } else {
            let limited = hits.min(count);
            (limited, current_text.replacen(old, new, limited))
        };
        let tree = self.working_mut()?;
        tree.nodes[index].text = next_text;
        Ok(replaced)
    }

    // ── 事务 / 撤销（3）──

    fn transaction(&mut self, label: Option<&str>) -> Result<(), PluginApiError> {
        self.require_write()?;
        self.begin_working();
        if let Some(txn) = self.txn.as_mut() {
            txn.depth += 1;
            if txn.depth == 1 {
                if let Some(text) = label {
                    txn.label = Some(text.to_string());
                }
            }
        }
        Ok(())
    }

    fn undo_label(&self) -> Result<Option<String>, PluginApiError> {
        self.require_read()?;
        Ok(self.doc.undo_label.clone())
    }

    fn history_depth(&self) -> Result<usize, PluginApiError> {
        self.require_read()?;
        Ok(self.doc.history_depth)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// LayoutHooks 注解层（§4.5 红线：只回注解，不改几何）
// ─────────────────────────────────────────────────────────────────────────────

/// `after_layout` 能拿到的**只读**排版结果 + 只能回注解的钩子。
///
/// 红线（`plugin-spec.md` §4.5 / `engine-capability-spec.md` §9.2.2）：插件**不许改几何**。
/// 本 trait 从签名上就做不到：参数是对排版结果的只读借用，返回类型里没有任何可写句柄；
/// 想改版面 → 改文档 + 触发重排。判据
/// `tests/plugin_api.rs::test_layout_hook_cannot_change_geometry`（调用前后逐字段相等）。
///
/// 注：本 trait 是宿主侧 Rust 钩子面（不是 RPC 面）。T-067 的 RPC 适配层会按
/// `plugin-spec.md` §3.7 把 `LayoutResult` 投影成只含 `block_ids`/`glyph_count` 的
/// 摘要再给插件进程，本层只负责"注解通道"的宿主侧形状与红线。
pub trait LayoutHooks {
    /// 排版完成后回调：**只读**排版结果，返回注解（page / block / rect / kind）。
    fn after_layout(&self, layout: &LayoutResult) -> Vec<Annotation>;
}

/// 注解类型（`plugin-spec.md` §4.5 的 `LayerAnnotations` 的宿主侧形状）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Annotation {
    /// 页号（0 基）
    pub page: usize,
    /// 关联的块（`None` = 页级注解，如整页水印/警告）
    pub block: Option<BlockId>,
    /// 页内矩形（`None` = 不画矩形，只记一条语义注解）
    pub rect: Option<AnnotationRect>,
    /// 注解种类（决定 UI 画什么颜色/图标）
    pub kind: AnnotationKind,
}

/// 页内矩形（1/1000 pt 定点，ADR-0002；坐标原点 = 版心左上、y 向下）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnnotationRect {
    /// 左边 x
    pub x: Length,
    /// 上边 y
    pub y: Length,
    /// 宽
    pub width: Length,
    /// 高
    pub height: Length,
}

/// 注解种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationKind {
    /// 高亮（选题/重点）
    Highlight,
    /// 警告（缺字/溢出等；只提示，不改版面）
    Warning,
    /// 信息（统计/提示）
    Info,
}
