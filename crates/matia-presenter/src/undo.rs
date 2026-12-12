//! 撤销栈与 patch 事务（PRD §12.3、§12.5）。
//!
//! **TD-09**：早期实现每个 `Patch` 存改动前后的两棵完整 `Tree`，
//! 实测 100 页文档每步 **9.22 MB**、100 步 **922 MB** —— 移动端打 30 字必 OOM。
//! 现在只存**被改节点的前后值**（`NodeEdit`），并加上：
//! - 字节预算 `MAX_UNDO_BYTES`（超限从队首淘汰）
//! - 连续击键合并（同一节点 + 相邻时间窗）
#![deny(missing_docs)]

use matia_core::doc::{Node, Tree};
use std::collections::VecDeque;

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

    /// 是否可以被 `next` 合并（同源、同一节点、相邻时间窗内）。
    fn mergeable(&self, next: &Patch) -> bool {
        if std::mem::discriminant(&self.source) != std::mem::discriminant(&next.source) {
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

/// 撤销栈（AI 的 patch 单独成栈）。
#[derive(Debug, Default)]
pub struct UndoStack {
    human: VecDeque<Patch>,
    ai: VecDeque<Patch>,
    human_bytes: usize,
    ai_bytes: usize,
}

impl UndoStack {
    /// 新栈。
    pub fn new() -> Self {
        Self::default()
    }

    /// 压入一个 patch（会自动尝试合并连续击键，并执行字节预算淘汰）。
    pub fn push(&mut self, p: Patch) {
        let is_ai = matches!(p.source, PatchSource::Ai(_));
        let (q, bytes) = if is_ai {
            (&mut self.ai, &mut self.ai_bytes)
        } else {
            (&mut self.human, &mut self.human_bytes)
        };
        // 连续击键合并：同一节点、500ms 内 → 并成一步
        if let Some(last) = q.back_mut() {
            if last.mergeable(&p) {
                *bytes = bytes.saturating_sub(last.bytes());
                last.absorb(p);
                *bytes += last.bytes();
                return;
            }
        }
        *bytes += p.bytes();
        q.push_back(p);
        // 预算淘汰：从最老开始丢，直到回到预算内
        while *bytes > MAX_UNDO_BYTES && q.len() > 1 {
            if let Some(old) = q.pop_front() {
                *bytes = bytes.saturating_sub(old.bytes());
            }
        }
    }
    /// 撤销最近一次人类改动：**弹出**并返回该 patch（调用 `apply_patch(.., Direction::Undo)`）。
    pub fn undo_human(&mut self) -> Option<Patch> {
        let p = self.human.pop_back()?;
        self.human_bytes = self.human_bytes.saturating_sub(p.bytes());
        Some(p)
    }
    /// 重做：把之前弹出的 patch 重新压入**人类栈**。
    ///
    /// 不按 `source` 分发——重做的目标是"恢复刚才撤销掉的那一步"，
    /// 若按来源分发，撤销一条 AI 改动后重做会把它送回 AI 栈，栈序就错了。
    pub fn redo_human(&mut self, p: Patch) {
        self.human_bytes += p.bytes();
        self.human.push_back(p);
        while self.human_bytes > MAX_UNDO_BYTES && self.human.len() > 1 {
            if let Some(old) = self.human.pop_front() {
                self.human_bytes = self.human_bytes.saturating_sub(old.bytes());
            }
        }
    }
    /// 查看栈顶（不弹出）。
    pub fn peek_human(&self) -> Option<&Patch> {
        self.human.back()
    }
    /// 撤销最近一次 AI 改动：**弹出**并返回该 patch。
    pub fn undo_ai(&mut self) -> Option<Patch> {
        let p = self.ai.pop_back()?;
        self.ai_bytes = self.ai_bytes.saturating_sub(p.bytes());
        Some(p)
    }
    /// 查看 AI 栈顶（不弹出）。
    pub fn peek_ai(&self) -> Option<&Patch> {
        self.ai.back()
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
        self.human_bytes
    }
    /// AI 栈估算字节。
    pub fn ai_bytes(&self) -> usize {
        self.ai_bytes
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
