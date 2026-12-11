//! 命令注册表：三端共用，总数钉死（ADR-0006）。
#![deny(missing_docs)]

use std::sync::OnceLock;

/// 一条命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    /// 命令 ID（`area.action`）
    pub id: &'static str,
    /// 多语言标题键
    pub title_key: &'static str,
}

/// 命令分组与条数（开发文档 §12.3）。
pub const GROUPS: &[(&str, usize)] = &[
    ("file", 18),
    ("edit", 16),
    ("text", 18),
    ("para", 18),
    ("insert", 26),
    ("table", 24),
    ("exercise", 22),
    ("graphics", 26),
    ("style", 14),
    ("view", 14),
    ("window", 8),
    ("ai", 6),
    ("version", 8),
    ("help", 12),
];

/// 命令总数（必须等于 `GROUPS` 之和）。
pub const COMMAND_COUNT: usize = 230;

static REGISTRY: OnceLock<Vec<Command>> = OnceLock::new();

/// 构建完整命令表（确定性：顺序与内容固定）。
///
/// 内存：ID 字符串**只泄漏一次**（进程生命周期内有效），
/// 由 `OnceLock` 保证；重复调用不会再产生新的泄漏。
pub fn registry() -> &'static [Command] {
    REGISTRY.get_or_init(|| {
        let mut out = Vec::with_capacity(COMMAND_COUNT);
        for (group, n) in GROUPS {
            for i in 0..*n {
                // 进程级常量表，只初始化一次，生命周期 = 进程
                let id: &'static str = Box::leak(format!("{group}.cmd{i:02}").into_boxed_str()); // LEAK-OK
                let key: &'static str =
                    Box::leak(format!("{group}.cmd{i:02}.title").into_boxed_str()); // LEAK-OK
                out.push(Command { id, title_key: key });
            }
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_command_registry_is_platform_independent() {
        let reg = registry();
        assert_eq!(reg.len(), COMMAND_COUNT, "命令总数被钉死，三端必须一致");
        let sum: usize = GROUPS.iter().map(|(_, n)| *n).sum();
        assert_eq!(sum, COMMAND_COUNT, "分组之和必须等于总数");
        // 第二次调用必须返回同一块内存（证明没有重复泄漏）
        let again = registry();
        assert!(std::ptr::eq(reg, again), "registry() 必须返回同一份表");
        assert_eq!(reg, again);
    }

    #[test]
    fn test_command_ids_unique() {
        let mut ids: Vec<&str> = registry().iter().map(|c| c.id).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "命令 ID 必须唯一");
    }
}
