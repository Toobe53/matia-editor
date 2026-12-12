//! 撤销栈与 patch 事务（PRD §12.3、§12.5）。
//!
//! **TD-09**：早期实现每个 `Patch` 存改动前后的两棵完整 `Tree`，
//! 实测 100 页文档每步 **9.22 MB**、100 步 **922 MB** —— 移动端打 30 字必 OOM。
//! 现在只存**被改节点的前后值**（`NodeEdit`），并加上：
//! - 字节预算 `MAX_UNDO_BYTES`（超限从队首淘汰）
//! - 连续击键合并（同一节点 + 相邻时间窗）
//!
//! **T-065（插件撤销分桶，`plugin-spec.md` §5.9 的 O2）**：
//! - 来源加 [`PatchSource::Plugin`]：**每个插件一个独立桶**，撤销/重做不串桶；
//! - [`Patch::mergeable`] 改用**精确来源比较**（`PartialEq`，`Ai`/`Plugin` 比名字）——
//!   旧的 `std::mem::discriminant` 只比变体种类，`Plugin("A")` 与 `Plugin("B")`
//!   判别式相同会被误合并（`docs/ai/context.md` 已知坑 10）；
//! - 每条 patch 进栈时分配**全局单调 `seq`**；全局撤销取所有桶顶里 `seq` 最大的那条
//!   （桶的归属与全局撤销顺序解耦）。
#![deny(missing_docs)]

use matia_core::doc::{Node, Tree};
use std::collections::{BTreeMap, VecDeque};

/// 撤销栈字节预算（64 MiB）：超出后从队列头部（最老）淘汰。
pub const MAX_UNDO_BYTES: usize = 64 << 20;

/// 连续击键合并窗口（毫秒）：同一节点在此窗口内的改动合并为一步撤销。
pub const MERGE_WINDOW_MS: u64 = 500;

/// 改动来源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchSource {
    /// 人
    Human,
    /// AI（记录模型名）
    Ai(String),
    /// 导入
    Import,
    /// 插件（记录插件 id；每个 id 一个独立撤销桶，见 `plugin-spec.md` §5.9）
    Plugin(String),
}

/// 一个节点的改动。`None` 表示该侧不存在（新增/删除）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeEdit {
    /// 节点在 `Tree::nodes` 里的下标
    pub index: usize,
    /// 改动前（`None` = 新增）
    pub before: Option<Node>,
    /// 改动后（`None` = 删除）
    pub after: Option<Node>,
}

impl NodeEdit {
    /// 估算本条目占用字节（结构体 + 字符串堆分配）。
    fn bytes(&self) -> usize {
        fn node_bytes(n: &Option<Node>) -> usize {
            match n {
                None => 0,
                Some(n) => std::mem::size_of::<Node>() + n.id.len() + n.kind.len() + n.text.len(),
            }
        }
        std::mem::size_of::<Self>() + node_bytes(&self.before) + node_bytes(&self.after)
    }

    /// 该改动影响的节点下标（用于击键合并）。
    fn key(&self) -> usize {
        self.index
    }
}

/// 一次可撤销的改动（节点级 diff）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patch {
    /// 来源
    pub source: PatchSource,
    /// 被改动的节点
    pub edits: Vec<NodeEdit>,
    /// 产生时间（毫秒，用于击键合并；测试里可手工指定）
    pub at_ms: u64,
}

impl Patch {
    /// 由"前后两棵树"计算 diff。**这是唯一入口**——不要在别处构造 `Patch`。
    pub fn from_diff(before: &Tree, after: &Tree, source: PatchSource, at_ms: u64) -> Self {
        let mut edits = Vec::new();
        let n = before.nodes.len().max(after.nodes.len());
        for i in 0..n {
            let b = before.nodes.get(i);
            let a = after.nodes.get(i);
            if b != a {
                edits.push(NodeEdit {
                    index: i,
                    before: b.cloned(),
                    after: a.cloned(),
                });
            }
        }
        Self {
            source,
            edits,
            at_ms,
        }
    }

    /// 估算占用字节。
    pub fn bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.edits.iter().map(NodeEdit::bytes).sum::<usize>()
    }

    /// 是否可以被 `next` 合并（**精确来源相等** + 同一节点 + 相邻时间窗内）。
    ///
    /// 与旧实现的区别（T-065）：旧版用 `std::mem::discriminant` 只比变体种类，
    /// `Plugin("A")` 与 `Plugin("B")` 判别式相同 → 两个插件的改动会被误合并。
    /// 现在改用 `PartialEq` 精确比较：`Ai`/`Plugin` 连名字一起比（`engine-capability-spec.md`
    /// §9.3 坑 1），其它变体无载荷、等价于旧语义。
    ///
    /// **插件 patch 一律不合并**（`plugin-spec.md` §3.5 R4：一次插件调用 = 一次语义操作）。
    /// 因此 500 ms 击键合并窗口只服务连续输入（Human；Ai 同模型的既有语义保持不变）。
    fn mergeable(&self, next: &Patch) -> bool {
        if self.source != next.source {
            return false;
        }
        if matches!(self.source, PatchSource::Plugin(_)) {
            return false;
        }
        if next.at_ms.saturating_sub(self.at_ms) > MERGE_WINDOW_MS {
            return false;
        }
        self.edits.len() == 1 && next.edits.len() == 1 && self.edits[0].key() == next.edits[0].key()
    }

    /// 合并 `next` 到自身：保留最早的 `before` 与最新的 `after`。
    fn absorb(&mut self, next: Patch) {
        if let (Some(a), Some(b)) = (self.edits.first_mut(), next.edits.first()) {
            a.after = b.after.clone();
            self.at_ms = next.at_ms;
        }
    }
}

/// 应用方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// 撤销：把节点恢复成 `before`
    Undo,
    /// 重做：把节点恢复成 `after`
    Redo,
}

/// 把 patch 应用到树上，返回新树（不改原树）。
pub fn apply_patch(tree: &Tree, patch: &Patch, dir: Direction) -> Tree {
    let mut out = tree.clone();
    for e in &patch.edits {
        let target = match dir {
            Direction::Undo => &e.before,
            Direction::Redo => &e.after,
        };
        match target {
            Some(node) => {
                if e.index < out.nodes.len() {
                    out.nodes[e.index] = node.clone();
                } else {
                    out.nodes.push(node.clone());
                }
            }
            None => {
                if e.index < out.nodes.len() {
                    out.nodes.remove(e.index);
                }
            }
        }
    }
    out
}

/// 桶内条目：patch + 全局单调序号（O2 的跨桶排序键，`plugin-spec.md` §5.9）。
#[derive(Debug)]
struct Entry {
    patch: Patch,
    seq: u64,
}

/// 一个撤销桶：LIFO 队列 + 独立字节预算（与旧实现 human/ai 两桶的淘汰行为一致）。
#[derive(Debug, Default)]
struct Bucket {
    entries: VecDeque<Entry>,
    bytes: usize,
}

impl Bucket {
    /// 压入一条 patch：先尝试与栈顶合并；合并后的条目取**新**的全局 seq
    /// ——合并条目代表"最新一次动作"，O2 的全局顺序必须以它的 seq 为准。
    ///
    /// 只有"紧接上一次推入"（全局 seq 连续）才允许合并：若中间插入了其它来源的
    /// patch，合并会把连续输入跨过那次动作并成一步，O2 的全局顺序随之失真
    /// （被合并条目的 seq 会越过中间动作）。因此跨来源交错时自动断开合并。
    fn push(&mut self, patch: Patch, seq: u64) {
        if let Some(last) = self.entries.back_mut() {
            let adjacent = last.seq.checked_add(1) == Some(seq);
            if adjacent && last.patch.mergeable(&patch) {
                self.bytes = self.bytes.saturating_sub(last.patch.bytes());
                last.patch.absorb(patch);
                last.seq = seq;
                self.bytes += last.patch.bytes();
                return;
            }
        }
        self.push_no_merge(patch, seq);
    }

    /// 压入一条 patch 且**不**尝试与栈顶合并（redo 恢复已弹出的一步，不许再合并）。
    fn push_no_merge(&mut self, patch: Patch, seq: u64) {
        self.bytes += patch.bytes();
        self.entries.push_back(Entry { patch, seq });
        // 预算淘汰：与旧实现一致，从最老开始丢，至少保留 1 条。
        while self.bytes > MAX_UNDO_BYTES && self.entries.len() > 1 {
            if let Some(old) = self.entries.pop_front() {
                self.bytes = self.bytes.saturating_sub(old.patch.bytes());
            }
        }
    }

    /// 弹出桶顶。
    fn pop(&mut self) -> Option<Entry> {
        let entry = self.entries.pop_back()?;
        self.bytes = self.bytes.saturating_sub(entry.patch.bytes());
        Some(entry)
    }

    /// 查看桶顶（不弹出）。
    fn peek(&self) -> Option<&Entry> {
        self.entries.back()
    }

    /// 桶深度。
    fn len(&self) -> usize {
        self.entries.len()
    }
}

/// 桶路由：全局扫描时用，`Plugin` 带 id 以便弹回目标桶。
///
/// 只被 T-065 的通道 API 使用（消费者是 T-066 宿主接线），先挂 `allow(dead_code)`，
/// 与 `layout/build.rs` 的"通道先落地、行为后接线"同一分工；接线后删除。
#[derive(Debug, Clone)]
#[allow(dead_code)]
enum Route {
    Human,
    Ai,
    Plugin(String),
}

/// 撤销栈：Human/Import 一个桶、AI 一个桶、**每个插件一个桶**（`plugin-spec.md` §5.9 的 O2）。
///
/// 桶的归属与全局撤销顺序**解耦**：每条 patch 进栈分配一个全局单调 `seq`；
/// 全局撤销取所有桶顶里 `seq` 最大的那条——用户按 Ctrl+Z 的顺序与"实际发生顺序"一致，
/// 而桶仍用于归属（按插件撤销）、预算淘汰与按插件回放。
#[derive(Debug, Default)]
pub struct UndoStack {
    /// 人类 + 导入（与旧实现一致：非 AI / 非插件都进这个桶）
    human: Bucket,
    /// AI（与旧实现一致：独立成桶）
    ai: Bucket,
    /// 每插件一桶：`BTreeMap` 查找/插入 `O(log P)`，P = 插件数
    plugins: BTreeMap<String, Bucket>,
    /// 下一个全局序号（只增；饱和递增，绝不 panic）
    next_seq: u64,
}

impl UndoStack {
    /// 新栈。
    pub fn new() -> Self {
        Self::default()
    }

    /// 取下一个全局序号（饱和递增，绝不 panic）。
    fn take_seq(&mut self) -> u64 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        seq
    }

    /// 压入一个 patch：按 `source` 自动路由到对应桶（插件按 id 一桶），并分配全局 `seq`。
    ///
    /// 合并只发生在**同一来源且精确相等**的相邻 patch 之间（见 `Patch::mergeable`）；
    /// 插件 patch 一律不合并（`plugin-spec.md` §3.5 R4：一次插件调用 = 一次语义操作）。
    pub fn push(&mut self, p: Patch) {
        let seq = self.take_seq();
        match p.source.clone() {
            PatchSource::Ai(_) => self.ai.push(p, seq),
            PatchSource::Plugin(id) => self.plugins.entry(id).or_default().push(p, seq),
            PatchSource::Human | PatchSource::Import => self.human.push(p, seq),
        }
    }
    /// 撤销最近一次人类改动：**弹出**并返回该 patch（调用 `apply_patch(.., Direction::Undo)`）。
    pub fn undo_human(&mut self) -> Option<Patch> {
        self.human.pop().map(|entry| entry.patch)
    }
    /// 重做：把之前弹出的 patch 重新压入**人类栈**。
    ///
    /// 不按 `source` 分发——重做的目标是"恢复刚才撤销掉的那一步"，
    /// 若按来源分发，撤销一条 AI 改动后重做会把它送回 AI 栈，栈序就错了。
    /// 这是旧的壳层兼容入口；插件 patch 请用 [`UndoStack::redo_any`] 按来源回原桶，
    /// 不要经这里塞进人类栈（`engine-capability-spec.md` §9.3 坑 2）。
    pub fn redo_human(&mut self, p: Patch) {
        let seq = self.take_seq();
        self.human.push_no_merge(p, seq);
    }
    /// 查看栈顶（不弹出）。
    pub fn peek_human(&self) -> Option<&Patch> {
        self.human.peek().map(|entry| &entry.patch)
    }
    /// 撤销最近一次 AI 改动：**弹出**并返回该 patch。
    pub fn undo_ai(&mut self) -> Option<Patch> {
        self.ai.pop().map(|entry| entry.patch)
    }
    /// 查看 AI 栈顶（不弹出）。
    pub fn peek_ai(&self) -> Option<&Patch> {
        self.ai.peek().map(|entry| &entry.patch)
    }
    /// 人类栈深度。
    pub fn human_len(&self) -> usize {
        self.human.len()
    }
    /// AI 栈深度。
    pub fn ai_len(&self) -> usize {
        self.ai.len()
    }
    /// 人类栈估算字节。
    pub fn human_bytes(&self) -> usize {
        self.human.bytes
    }
    /// AI 栈估算字节。
    pub fn ai_bytes(&self) -> usize {
        self.ai.bytes
    }
}

// ── T-065 通道 API：插件桶 + 全局 seq 跨桶撤销（`plugin-spec.md` §5.9 的 O2） ──
//
// 消费者是 T-066 的宿主撤销调度（与 `undo.rs` 同 crate，故 `pub(crate)` 够用），
// 当前 crate 内没有生产调用者。按仓库既有分工（`layout/build.rs:212-214` 的
// "通道先落地、行为后接线"）在这个 impl 块挂 `#[allow(dead_code)]`——
// 否则 clippy 的 `-D dead-code` 会因"只有测试调用"而红；T-066 接线后删除该属性。
// （`tools/check-dead-code.py` 只看字面 `pub fn`，本块的 pub(crate) 不在它的判据里；
//   `tools/api-surface.txt` 的登记按 R8 门禁的实际正则执行，见该文件说明。）
#[allow(dead_code)]
impl UndoStack {
    /// 插件桶深度（插件不存在返回 0）。
    pub(crate) fn plugin_len(&self, plugin_id: &str) -> usize {
        self.plugins.get(plugin_id).map_or(0, Bucket::len)
    }

    /// 查看某插件桶的栈顶（不弹出）。
    pub(crate) fn peek_plugin(&self, plugin_id: &str) -> Option<&Patch> {
        self.plugins
            .get(plugin_id)
            .and_then(Bucket::peek)
            .map(|entry| &entry.patch)
    }

    /// 撤销某插件最近一次改动：**从该插件桶弹出**并返回该 patch。
    ///
    /// 只动这一个桶——其它插件、人类、AI 的栈顶都不受影响。
    pub(crate) fn undo_plugin(&mut self, plugin_id: &str) -> Option<Patch> {
        self.plugins
            .get_mut(plugin_id)?
            .pop()
            .map(|entry| entry.patch)
    }

    /// 重做：把之前弹出的插件 patch 重新压入**同一个插件桶**（不尝试合并）。
    pub(crate) fn redo_plugin(&mut self, plugin_id: &str, p: Patch) {
        let seq = self.take_seq();
        self.plugins
            .entry(plugin_id.to_string())
            .or_default()
            .push_no_merge(p, seq);
    }

    /// 重做：按 `p.source` 把 patch 送回**原来的桶**（插件回插件桶、AI 回 AI 桶）。
    ///
    /// 与 [`UndoStack::redo_human`] 的区别：后者是旧壳层兼容入口，一律进人类栈；
    /// 本方法是 T-065 起的正确入口，避免插件 patch 被塞进人类栈
    /// （`engine-capability-spec.md` §9.3 坑 2）。规格里原名 `redo`，本轮按"泛名不进
    /// 公开面"的裁定改名 `redo_any`（`pub(crate)`，T-066 接线时再定可见性）。
    pub(crate) fn redo_any(&mut self, p: Patch) {
        match p.source.clone() {
            PatchSource::Ai(_) => {
                let seq = self.take_seq();
                self.ai.push_no_merge(p, seq);
            }
            PatchSource::Plugin(id) => self.redo_plugin(&id, p),
            PatchSource::Human | PatchSource::Import => {
                let seq = self.take_seq();
                self.human.push_no_merge(p, seq);
            }
        }
    }

    /// 所有桶的桶顶里全局 `seq` 最大的那个桶（桶内 `seq` 严格递增 → 只需看桶顶）。
    fn latest_route(&self) -> Option<Route> {
        let mut best: Option<(u64, Route)> =
            self.human.peek().map(|entry| (entry.seq, Route::Human));
        if let Some(entry) = self.ai.peek() {
            if best.as_ref().is_none_or(|(seq, _)| entry.seq > *seq) {
                best = Some((entry.seq, Route::Ai));
            }
        }
        for (id, bucket) in &self.plugins {
            if let Some(entry) = bucket.peek() {
                if best.as_ref().is_none_or(|(seq, _)| entry.seq > *seq) {
                    best = Some((entry.seq, Route::Plugin(id.clone())));
                }
            }
        }
        best.map(|(_, route)| route)
    }

    /// 全局最新一条可撤销 patch 的序号（空栈返回 `None`）。
    ///
    /// "最新" = 所有桶顶里全局 `seq` 最大的那条，与 [`UndoStack::undo_last_any`] 选同一条；
    /// 撤销后它会回退到剩余条目里最大的 `seq`（不是"上次分配过的最大 seq"）。
    pub(crate) fn last_seq(&self) -> Option<u64> {
        match self.latest_route()? {
            Route::Human => self.human.peek().map(|entry| entry.seq),
            Route::Ai => self.ai.peek().map(|entry| entry.seq),
            Route::Plugin(id) => self
                .plugins
                .get(&id)
                .and_then(Bucket::peek)
                .map(|entry| entry.seq),
        }
    }

    /// 按全局 `seq` 撤销**最新的那一条**（O2）：弹出并返回 `(来源标签, patch)`。
    ///
    /// - 顺序：取所有桶顶里 `seq` 最大者，因此 Human / AI / 各插件的改动按**实际发生顺序**撤销；
    /// - 不串桶：弹出的 patch 来自它自己的桶，其它桶的栈顶不受影响；
    /// - 来源标签交给调用方做策略判断（例如 `plugin-spec.md` §5.9 的
    ///   `undo_scope = "isolated"` 插件是否参与 Ctrl+Z），本方法不替调用方做跨插件决策。
    ///
    /// 返回值里的 `PatchSource` 是 patch 自身的来源（由 `Patch::from_diff` 唯一入口写入）。
    pub(crate) fn undo_last_any(&mut self) -> Option<(PatchSource, Patch)> {
        let patch = match self.latest_route()? {
            Route::Human => self.undo_human()?,
            Route::Ai => self.undo_ai()?,
            Route::Plugin(id) => self.undo_plugin(&id)?,
        };
        let source = patch.source.clone();
        Some((source, patch))
    }
}

/// 一次事务操作的函数类型（clippy: 复杂类型起别名）。
pub type TxnOp = fn(&Tree) -> Result<Tree, String>;

/// 事务：任一 op 失败则整体回滚。
pub fn apply_txn<F>(root: &Tree, ops: &[F]) -> Result<Tree, String>
where
    F: Fn(&Tree) -> Result<Tree, String>,
{
    let mut cur = root.clone();
    for (i, op) in ops.iter().enumerate() {
        cur = match op(&cur) {
            Ok(next) => next,
            Err(e) => return Err(format!("op#{i} 失败，已整体回滚：{e}")),
        };
    }
    Ok(cur)
}

#[cfg(test)]
mod tests {
    use super::*;
    use matia_core::doc::NodeProps;

    fn node(id: &str, text: &str) -> Node {
        Node {
            id: id.into(),
            kind: "Paragraph".into(),
            parent: None,
            unknown: false,
            text: text.into(),
            props: NodeProps::default(),
        }
    }

    fn tree(n: usize) -> Tree {
        Tree {
            format_version: 3,
            nodes: (0..n).map(|i| node(&format!("p-{i:04}"), "正文")).collect(),
        }
    }

    /// 把 `tree.nodes[0].text` 改成 `text` 并压栈（来源、时间显式指定）。
    fn push_text(
        stack: &mut UndoStack,
        tree: &mut Tree,
        source: PatchSource,
        text: &str,
        at_ms: u64,
    ) {
        let mut after = tree.clone();
        after.nodes[0].text = text.into();
        stack.push(Patch::from_diff(tree, &after, source, at_ms));
        *tree = after;
    }

    #[test]
    fn test_undo_stack_ai_separate() {
        let t = tree(1);
        let mut s = UndoStack::new();
        s.push(Patch::from_diff(&t, &t, PatchSource::Human, 0));
        s.push(Patch::from_diff(
            &t,
            &t,
            PatchSource::Ai("model-x".into()),
            10_000,
        ));
        assert_eq!(s.human_len(), 1);
        assert_eq!(s.ai_len(), 1);
        let popped = s.undo_ai().expect("AI 栈非空");
        assert_eq!(popped.source, PatchSource::Ai("model-x".into()));
        assert_eq!(s.ai_len(), 0, "撤销必须真正弹出");
        s.redo_human(popped);
        assert_eq!(s.human_len(), 2, "重做后进入人类栈");
        assert!(s.peek_human().is_some());
    }

    #[test]
    fn test_undo_patch_roundtrip_is_exact() {
        // 撤销/重做必须逐节点还原（不是"看起来一样"）
        let before = tree(5);
        let mut after = before.clone();
        after.nodes[2].text = "改过的正文".into();
        after.nodes.push(node("p-0005", "新增"));

        let p = Patch::from_diff(&before, &after, PatchSource::Human, 0);
        assert_eq!(p.edits.len(), 2, "只应记录被改的 2 处，不是整棵树");
        assert_eq!(apply_patch(&after, &p, Direction::Undo), before);
        assert_eq!(apply_patch(&before, &p, Direction::Redo), after);
    }

    #[test]
    fn test_undo_memory_is_bounded_per_patch() {
        // TD-09 回归：单步内存必须与"改动量"成正比，不能与文档规模成正比
        let small = tree(100);
        let big = tree(3000);
        let mut s2 = small.clone();
        s2.nodes[10].text = "x".into();
        let mut b2 = big.clone();
        b2.nodes[10].text = "x".into();

        let ps = Patch::from_diff(&small, &s2, PatchSource::Human, 0);
        let pb = Patch::from_diff(&big, &b2, PatchSource::Human, 0);
        // 100 页文档（3000 节点）改一个字：应远小于 1MB（旧实现 9.22MB）
        assert!(
            pb.bytes() < 1024 * 1024,
            "单步 patch 应 < 1MB，实测 {} 字节",
            pb.bytes()
        );
        // 且与文档规模无关（同量级改动）
        assert!(
            pb.bytes() < ps.bytes() * 4,
            "patch 大小不应随文档规模增长：小 {} / 大 {}",
            ps.bytes(),
            pb.bytes()
        );
    }

    #[test]
    fn test_undo_stack_budget_evicts_oldest() {
        // 100 页文档、3000 步 → 必须被预算裁掉，且栈不为空
        let t = tree(3000);
        let mut s = UndoStack::new();
        for i in 0..3000u64 {
            let mut after = t.clone();
            after.nodes[0].text = format!("第{i}次输入");
            s.push(Patch::from_diff(&t, &after, PatchSource::Human, i * 1000));
        }
        assert!(
            s.human_bytes() <= MAX_UNDO_BYTES,
            "栈占用 {} 超过预算 {}",
            s.human_bytes(),
            MAX_UNDO_BYTES
        );
        assert!(s.human_len() > 0, "淘汰后不能把栈清空");
    }

    #[test]
    fn test_undo_merges_consecutive_keystrokes() {
        // 同一节点 500ms 内的连续输入合并成一步
        let t = tree(1);
        let mut s = UndoStack::new();
        for (i, text) in ["中", "中文", "中文排"].iter().enumerate() {
            let mut after = t.clone();
            after.nodes[0].text = (*text).into();
            s.push(Patch::from_diff(
                &t,
                &after,
                PatchSource::Human,
                i as u64 * 100,
            ));
        }
        assert_eq!(s.human_len(), 1, "连续击键应合并为一步");
        let p = s.undo_human().expect("非空");
        assert_eq!(
            p.edits[0].before.as_ref().map(|n| n.text.as_str()),
            Some("正文")
        );
        assert_eq!(
            p.edits[0].after.as_ref().map(|n| n.text.as_str()),
            Some("中文排")
        );
    }

    #[test]
    fn test_undo_does_not_merge_across_window_or_nodes() {
        let t = tree(2);
        let mut s = UndoStack::new();
        let mut a1 = t.clone();
        a1.nodes[0].text = "a".into();
        s.push(Patch::from_diff(&t, &a1, PatchSource::Human, 0));
        // 超过窗口
        let mut a2 = a1.clone();
        a2.nodes[0].text = "ab".into();
        s.push(Patch::from_diff(&a1, &a2, PatchSource::Human, 2000));
        assert_eq!(s.human_len(), 2, "超过 500ms 不得合并");
        // 不同节点
        let mut a3 = a2.clone();
        a3.nodes[1].text = "b".into();
        s.push(Patch::from_diff(&a2, &a3, PatchSource::Human, 2100));
        assert_eq!(s.human_len(), 3, "不同节点不得合并");
    }

    // ── T-065：插件撤销分桶（`plugin-spec.md` §5.9 的 O2） ──

    #[test]
    fn test_undo_does_not_merge_across_plugins() {
        // 两个不同插件在 500ms 内改同一节点 → 各自桶里各 1 条，**不得合并成 1 条**。
        // 加 `Plugin(String)` 后 `mergeable` 必须精确比较来源：`Plugin("A")` 与
        // `Plugin("B")` 的 discriminant 相同，旧实现会把它们误判成"可合并"
        // （`docs/ai/context.md` 已知坑 10）。
        let t = tree(1);
        let mut s = UndoStack::new();
        let mut cur = t.clone();
        push_text(&mut s, &mut cur, PatchSource::Plugin("A".into()), "A1", 0);
        push_text(&mut s, &mut cur, PatchSource::Plugin("B".into()), "B1", 100);
        assert_eq!(s.plugin_len("A"), 1, "插件 A 桶深度");
        assert_eq!(s.plugin_len("B"), 1, "插件 B 桶深度");
        assert_eq!(
            s.peek_plugin("A").map(|p| p.source.clone()),
            Some(PatchSource::Plugin("A".into())),
            "A 桶里必须是 A 的 patch"
        );
        assert_eq!(
            s.peek_plugin("B").map(|p| p.source.clone()),
            Some(PatchSource::Plugin("B".into())),
            "B 桶里必须是 B 的 patch"
        );
        assert_eq!(s.human_len(), 0, "插件 patch 不得进人类桶");
        assert_eq!(s.ai_len(), 0, "插件 patch 不得进 AI 桶");
        // 同插件在 500ms 内的连续 push **也不合并**（plugin-spec §3.5 R4：
        // 一次插件调用 = 一次语义操作；这样"撤销此插件的全部改动"才能逐条回放）。
        push_text(&mut s, &mut cur, PatchSource::Plugin("A".into()), "A2", 200);
        assert_eq!(
            s.plugin_len("A"),
            2,
            "插件 patch 一律不合并（plugin-spec §3.5 R4）"
        );
        // 撤销 A 的最新一条：只动 A 桶，别的桶不受影响
        let a2 = s.undo_plugin("A").expect("A 桶非空");
        assert_eq!(a2.source, PatchSource::Plugin("A".into()));
        assert_eq!(
            a2.edits[0].after.as_ref().map(|n| n.text.as_str()),
            Some("A2"),
            "undo_plugin(\"A\") 必须弹出 A 的最新一步"
        );
        assert_eq!(
            a2.edits[0].before.as_ref().map(|n| n.text.as_str()),
            Some("B1"),
            "A2 的 before 是 B1：交错改动没有串味"
        );
        assert_eq!(s.plugin_len("A"), 1, "撤一条后 A 桶深度");
        assert_eq!(s.plugin_len("B"), 1, "撤销 A 不得动 B 的桶");
        assert_eq!(s.human_len(), 0, "撤销 A 不得动人类桶");
    }

    #[test]
    fn test_undo_global_order_across_sources() {
        // O2（plugin-spec §5.9）：每条 patch 带全局 seq；全局撤销取所有桶里 seq 最大者。
        // 交错 push：Human → PluginA → PluginB → Human，全局顺序必须是后进先出。
        let t = tree(1);
        let mut s = UndoStack::new();
        let mut cur = t.clone();
        push_text(&mut s, &mut cur, PatchSource::Human, "H0", 0);
        push_text(&mut s, &mut cur, PatchSource::Plugin("A".into()), "A1", 100);
        push_text(&mut s, &mut cur, PatchSource::Plugin("B".into()), "B2", 200);
        push_text(&mut s, &mut cur, PatchSource::Human, "H3", 300);
        // H0 与 H3 之间隔着 A1/B2：全局 seq 不连续 → 不得合并成一步（O2 顺序不能失真）
        assert_eq!(
            s.human_len(),
            2,
            "人类桶 2 条（跨来源交错的两次输入不得合并）"
        );
        assert_eq!(s.plugin_len("A"), 1, "插件 A 桶 1 条");
        assert_eq!(s.plugin_len("B"), 1, "插件 B 桶 1 条");
        assert_eq!(
            s.last_seq(),
            Some(3),
            "全局最新 seq 是第 4 次 push（seq 从 0 起）"
        );
        // 每插件桶独立：撤销 A 只动 A 桶
        let a1 = s.undo_plugin("A").expect("A 桶非空");
        assert_eq!(a1.source, PatchSource::Plugin("A".into()));
        assert_eq!(
            a1.edits[0].after.as_ref().map(|n| n.text.as_str()),
            Some("A1")
        );
        assert_eq!(s.plugin_len("A"), 0, "A 桶已空");
        assert_eq!(s.plugin_len("B"), 1, "撤销 A 不得动 B 的桶");
        assert_eq!(s.human_len(), 2, "撤销 A 不得动人类桶");
        assert_eq!(s.last_seq(), Some(3), "A1 不是全局最新，全局最新仍是 H3");
        // 按全局 seq 依次取最新：H3 → B2 → H0（A1 已被按插件撤销）
        let (source, p) = s.undo_last_any().expect("还有可撤销项");
        assert_eq!(source, PatchSource::Human, "全局最新是人类 H3");
        assert_eq!(p.at_ms, 300, "返回的是 H3 那一步");
        assert_eq!(
            p.edits[0].after.as_ref().map(|n| n.text.as_str()),
            Some("H3")
        );
        assert_eq!(
            p.edits[0].before.as_ref().map(|n| n.text.as_str()),
            Some("B2")
        );
        assert_eq!(s.human_len(), 1, "undo_last_any 从人类桶弹出");
        assert_eq!(s.last_seq(), Some(2), "H3 撤销后全局最新是 B2");
        let (source, p) = s.undo_last_any().expect("还有可撤销项");
        assert_eq!(
            source,
            PatchSource::Plugin("B".into()),
            "其次是插件 B 的 B2"
        );
        assert_eq!(p.at_ms, 200);
        assert_eq!(
            p.edits[0].after.as_ref().map(|n| n.text.as_str()),
            Some("B2")
        );
        assert_eq!(s.plugin_len("B"), 0, "undo_last_any 从 B 的桶弹出");
        assert_eq!(s.last_seq(), Some(0), "B2 撤销后只剩最早的 H0");
        let (source, p) = s.undo_last_any().expect("还有可撤销项");
        assert_eq!(source, PatchSource::Human);
        assert_eq!(p.at_ms, 0);
        assert_eq!(
            p.edits[0].after.as_ref().map(|n| n.text.as_str()),
            Some("H0")
        );
        assert!(s.undo_last_any().is_none(), "桶空后返回 None");
        assert_eq!(s.last_seq(), None, "空栈没有全局 seq");
    }

    #[test]
    fn test_undo_merge_requires_exact_source() {
        // engine-capability-spec §9.3 坑 1：来源必须**精确**比较（`Ai`/`Plugin` 比名字）。
        // 两个不同判别式相同的来源在旧实现里会被误合并；这里钉住修正后的行为。
        let t = tree(1);
        let mut s = UndoStack::new();
        let mut cur = t.clone();
        // 同模型 AI 在窗口内仍合并：既有 AI 行为不变
        push_text(&mut s, &mut cur, PatchSource::Ai("m1".into()), "x1", 0);
        push_text(&mut s, &mut cur, PatchSource::Ai("m1".into()), "x2", 100);
        assert_eq!(
            s.ai_len(),
            1,
            "同模型 AI 的相邻改动仍合并（既有行为不回归）"
        );
        // 不同模型不得合并：discriminant 实现会把它们并成 1 条
        push_text(&mut s, &mut cur, PatchSource::Ai("m2".into()), "x3", 200);
        assert_eq!(s.ai_len(), 2, "不同 AI 模型必须精确比较、不得合并");
        let popped = s.undo_ai().expect("AI 桶非空");
        assert_eq!(popped.source, PatchSource::Ai("m2".into()));
        assert_eq!(
            popped.edits[0].after.as_ref().map(|n| n.text.as_str()),
            Some("x3")
        );
    }

    #[test]
    fn test_redo_routes_patch_back_to_own_bucket() {
        // engine-capability-spec §9.3 坑 2：插件 patch 撤销后重做必须回插件桶，
        // 不许经 redo_human 塞进人类栈。
        let t = tree(1);
        let mut s = UndoStack::new();
        let mut cur = t.clone();
        push_text(&mut s, &mut cur, PatchSource::Plugin("A".into()), "A1", 0);
        push_text(&mut s, &mut cur, PatchSource::Human, "H1", 100);
        let pa = s.undo_plugin("A").expect("A 桶非空");
        assert_eq!(s.plugin_len("A"), 0, "撤销后 A 桶为空");
        s.redo_any(pa);
        assert_eq!(s.plugin_len("A"), 1, "redo_any 必须把插件 patch 送回插件桶");
        assert_eq!(s.human_len(), 1, "redo_any 不得把插件 patch 塞进人类栈");
        assert_eq!(
            s.peek_plugin("A").map(|p| p.source.clone()),
            Some(PatchSource::Plugin("A".into())),
            "插件桶顶是 A 的 patch"
        );
        assert_eq!(
            s.peek_plugin("A")
                .and_then(|p| p.edits[0].after.as_ref())
                .map(|n| n.text.as_str()),
            Some("A1"),
            "重做恢复的是 A1 那一步"
        );
    }

    fn op_ok(d: &Tree) -> Result<Tree, String> {
        Ok(d.clone())
    }

    fn op_fail(_d: &Tree) -> Result<Tree, String> {
        Err("故意失败".into())
    }

    #[test]
    fn test_patch_txn_rollback() {
        let t = tree(1);
        let one: [TxnOp; 1] = [op_ok];
        let two: [TxnOp; 2] = [op_ok, op_fail];
        assert!(apply_txn(&t, &one).is_ok());
        let e = apply_txn(&t, &two).unwrap_err();
        assert!(e.contains("回滚"), "错误信息应说明已回滚: {e}");
    }
}
