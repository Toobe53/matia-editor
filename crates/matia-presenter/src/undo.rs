//! 撤销栈与 patch 事务（PRD §12.3、§12.5）。
#![deny(missing_docs)]

use matia_core::doc::Tree;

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

/// 一次可撤销的改动。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patch {
    /// 来源
    pub source: PatchSource,
    /// 改动前的文档快照
    pub before: Tree,
    /// 改动后的文档快照
    pub after: Tree,
}

/// 撤销栈（AI 的 patch 单独成栈）。
#[derive(Debug, Default)]
pub struct UndoStack {
    human: Vec<Patch>,
    ai: Vec<Patch>,
}

impl UndoStack {
    /// 压入一个 patch。
    pub fn push(&mut self, p: Patch) {
        match p.source {
            PatchSource::Ai(_) => self.ai.push(p),
            _ => self.human.push(p),
        }
    }
    /// 撤销最近一次人类改动：**弹出**并返回该 patch（调用方应回滚到 `before`）。
    pub fn undo_human(&mut self) -> Option<Patch> {
        self.human.pop()
    }
    /// 重做：把之前弹出的 patch 重新压入。
    pub fn redo_human(&mut self, p: Patch) {
        self.human.push(p);
    }
    /// 查看栈顶（不弹出）。
    pub fn peek_human(&self) -> Option<&Patch> {
        self.human.last()
    }
    /// 撤销最近一次 AI 改动：**弹出**并返回该 patch。
    pub fn undo_ai(&mut self) -> Option<Patch> {
        self.ai.pop()
    }
    /// 查看 AI 栈顶（不弹出）。
    pub fn peek_ai(&self) -> Option<&Patch> {
        self.ai.last()
    }
    /// 人类栈深度。
    pub fn human_len(&self) -> usize {
        self.human.len()
    }
    /// AI 栈深度。
    pub fn ai_len(&self) -> usize {
        self.ai.len()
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
    use matia_core::doc::{Node, Tree};

    fn tree() -> Tree {
        Tree {
            format_version: 2,
            nodes: vec![Node {
                id: "doc-0001".into(),
                kind: "Document".into(),
                parent: None,
                unknown: false,
                text: String::new(),
            }],
        }
    }

    #[test]
    fn test_undo_stack_ai_separate() {
        let t = tree();
        let mut s = UndoStack::default();
        s.push(Patch {
            source: PatchSource::Human,
            before: t.clone(),
            after: t.clone(),
        });
        s.push(Patch {
            source: PatchSource::Ai("model-x".into()),
            before: t.clone(),
            after: t.clone(),
        });
        assert_eq!(s.human_len(), 1);
        assert_eq!(s.ai_len(), 1);
        let popped = s.undo_ai().expect("AI 栈非空");
        assert_eq!(popped.source, PatchSource::Ai("model-x".into()));
        assert_eq!(s.ai_len(), 0, "撤销必须真正弹出");
        s.redo_human(popped);
        assert_eq!(s.human_len(), 2, "重做后进入人类栈");
        assert!(s.peek_human().is_some());
    }

    fn op_ok(d: &Tree) -> Result<Tree, String> {
        Ok(d.clone())
    }

    fn op_fail(_d: &Tree) -> Result<Tree, String> {
        Err("故意失败".into())
    }

    #[test]
    fn test_patch_txn_rollback() {
        let t = tree();
        let one: [TxnOp; 1] = [op_ok];
        let two: [TxnOp; 2] = [op_ok, op_fail];
        assert!(apply_txn(&t, &one).is_ok());
        let e = apply_txn(&t, &two).unwrap_err();
        assert!(e.contains("回滚"), "错误信息应说明已回滚: {e}");
    }
}
