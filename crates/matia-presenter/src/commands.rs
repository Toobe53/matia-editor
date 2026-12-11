//! 命令注册表：三端共用，总数钉死（ADR-0006）。
#![deny(missing_docs)]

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

/// 构建完整命令表（确定性：每次相同顺序、相同内容）。
pub fn registry() -> Vec<Command> {
    let mut out = Vec::with_capacity(COMMAND_COUNT);
    for (group, n) in GROUPS {
        for i in 0..*n {
            let id: &'static str = Box::leak(format!("{group}.cmd{i:02}").into_boxed_str());
            let key: &'static str = Box::leak(format!("{group}.cmd{i:02}.title").into_boxed_str());
            out.push(Command { id, title_key: key });
        }
    }
    out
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
        // 第二次构建必须完全一致
        assert_eq!(reg, registry());
    }
}
