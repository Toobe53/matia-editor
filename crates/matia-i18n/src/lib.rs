//! 五语言文案（PRD §20）。缺键在**构建期**暴露，不在运行期回退。
//!
//! 文案的真源是 `crates/matia-i18n/i18n/{zh-Hans,en,ja,ko,ar}.toml`，由 `build.rs`
//! 在编译时校验并生成 [`ENTRIES`]：任一语言缺任一必需键 → 构建脚本失败 → 编译失败
//! （STD-P13）。运行期 `t()` 的「查不到就返回键名」只是兜底显示，不是验收手段。
//!
//! 必需键 = 230 条命令标题（`{group}.cmd{NN}.title`，键由
//! `matia_presenter::commands` 的命令表派生）+ 13 个错误码（`error.MT-xxxx`）
//! + 5 个错误分类（`error.cat.*`）+ 8 条壳层文案。
#![deny(unsafe_code)] // 开发规范 §8：默认禁止 unsafe（FFI 层除外）
#![deny(missing_docs)]

/// 支持的语言。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    /// 简体中文
    ZhHans,
    /// 英文
    En,
    /// 日文
    Ja,
    /// 韩文
    Ko,
    /// 阿拉伯文（界面 RTL）
    Ar,
}

/// 全部语言。
pub const ALL: [Lang; 5] = [Lang::ZhHans, Lang::En, Lang::Ja, Lang::Ko, Lang::Ar];

/// 一条文案：键 + 五语言。
pub struct Entry {
    /// 键（`area.action`）
    pub key: &'static str,
    /// 五语言文案，顺序与 `ALL` 一致
    pub text: [&'static str; 5],
}

// 构建期生成：`pub const ENTRIES` / `KEY_COUNT` / `ERROR_CODES` / `REQUIRED_GROUPS` /
// `TEXT_LANG_ORDER`。生成失败 = 编译失败，这正是「缺键在构建期暴露」的实现方式。
include!(concat!(env!("OUT_DIR"), "/entries.rs"));

/// 取某语言的某键（缺键返回键本身，便于测试发现）。
pub fn t(lang: Lang, key: &str) -> &str {
    let idx = match lang {
        Lang::ZhHans => 0,
        Lang::En => 1,
        Lang::Ja => 2,
        Lang::Ko => 3,
        Lang::Ar => 4,
    };
    ENTRIES
        .iter()
        .find(|e| e.key == key)
        .map(|e| e.text[idx])
        .unwrap_or(key)
}

/// 该语言是否 RTL 界面。
pub fn is_rtl(lang: Lang) -> bool {
    matches!(lang, Lang::Ar)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_i18n_key_sets_equal() {
        // 每条文案五种语言都必须非空
        for e in ENTRIES {
            for (i, s) in e.text.iter().enumerate() {
                assert!(!s.trim().is_empty(), "键 {} 的第 {i} 种语言为空", e.key);
            }
        }
        // 键不重复
        let mut keys: Vec<&str> = ENTRIES.iter().map(|e| e.key).collect();
        keys.sort_unstable();
        let n = keys.len();
        keys.dedup();
        assert_eq!(n, keys.len(), "键有重复");
        // 五份语言表的键数必须一致，且与构建期生成的一致
        assert_eq!(ENTRIES.len(), KEY_COUNT, "ENTRIES 与 KEY_COUNT 不一致");
        assert_eq!(TEXT_LANG_ORDER.len(), ALL.len(), "语言表数量必须是 5");
    }

    #[test]
    fn test_i18n_lookup() {
        assert_eq!(t(Lang::ZhHans, "file.new"), "新建");
        assert_eq!(t(Lang::En, "file.new"), "New");
        assert_eq!(t(Lang::En, "no.such.key"), "no.such.key");
        assert!(is_rtl(Lang::Ar));
        assert!(!is_rtl(Lang::ZhHans));
    }

    /// A-03 的验收测试：命令表 230 条 × 5 语言，每条 `title_key` 都要有非空译文；
    /// 再加 13 个 `error.MT-*`。
    ///
    /// 期望值来自两处、且互相独立：
    /// - 命令侧来自 `matia_presenter::commands`（只作 dev-dependency：`matia-i18n` 是叶子
    ///   crate，普通依赖会让它反向依赖功能层，也会把 presenter 的编译拖进文案层）；
    /// - 错误码侧是下面写死的 14 个编号（不许从 `ERROR_CODES` 反推，否则把常量改小
    ///   断言就自己变绿了）。
    #[test]
    fn test_i18n_covers_all_command_title_keys() {
        use matia_presenter::commands::{self, COMMAND_COUNT, GROUPS};

        // 0) 构建期副本与 presenter 的真源必须逐项相同（防两处漂移）。
        assert_eq!(
            REQUIRED_GROUPS, GROUPS,
            "build.rs 的 GROUPS 副本与 matia_presenter::commands::GROUPS 不一致"
        );
        assert_eq!(
            REQUIRED_GROUPS.iter().map(|(_, n)| *n).sum::<usize>(),
            COMMAND_COUNT,
            "分组之和必须等于 COMMAND_COUNT"
        );

        // 1) 命令表本身：230 条，`title_key` = `{id}.title`。
        let reg = commands::registry();
        assert_eq!(reg.len(), COMMAND_COUNT, "命令表条数必须等于 COMMAND_COUNT");
        assert_eq!(COMMAND_COUNT, 230, "命令总数被钉死（ADR-0006）");

        // 2) 230 条命令标题 × 5 语言：非空，且不是「查不到返回键名」的兜底值。
        let mut checked = 0usize;
        for cmd in reg {
            assert_eq!(
                cmd.title_key,
                format!("{}.title", cmd.id),
                "title_key 必须由 id 派生"
            );
            for &lang in &ALL {
                let s = t(lang, cmd.title_key);
                assert_ne!(
                    s, cmd.title_key,
                    "缺键：{} 在 {lang:?} 里查不到，回退成了键名",
                    cmd.title_key
                );
                assert!(
                    !s.trim().is_empty(),
                    "空译文：{} 在 {lang:?} 里是空白",
                    cmd.title_key
                );
                checked += 1;
            }
        }
        assert_eq!(
            checked,
            COMMAND_COUNT * ALL.len(),
            "必须覆盖 230 × 5 个格子"
        );

        // 3) 14 个错误码 × 5 语言。类型 `[&str; 14]` 是编译期的条数钉死：
        //    与生成的 `ERROR_CODES: [&str; 14]` 长度不同会直接编译失败。
        let want_codes: [&str; 14] = [
            "MT-1001", "MT-1002", "MT-1003", "MT-1004", "MT-1005", "MT-2001", "MT-2002", "MT-2003",
            "MT-3001", "MT-3002", "MT-3003", "MT-4001", "MT-4002", "MT-5001",
        ];
        assert_eq!(ERROR_CODES, want_codes, "ERROR_CODES 与错误模型不一致");
        for code in want_codes {
            let key = format!("error.{code}");
            let entry = ENTRIES
                .iter()
                .find(|e| e.key == key)
                .unwrap_or_else(|| panic!("缺错误码文案：{key}"));
            for (i, &lang) in ALL.iter().enumerate() {
                assert!(
                    !entry.text[i].trim().is_empty(),
                    "空译文：{key} 在 {lang:?} 里是空白"
                );
            }
        }

        // 4) 键集合**逐个相等**（不是只对数）：命令标题键集合 == registry() 的
        //    title_key 集合；错误码键集合 == 上面写死的 13 个。数量对上但内容被换掉
        //    （例如把 file.cmd00.title 换成 file.cmd00.TITLE）也要红。
        let mut got_titles: Vec<&str> = ENTRIES
            .iter()
            .map(|e| e.key)
            .filter(|k| k.ends_with(".title"))
            .collect();
        got_titles.sort_unstable();
        let mut want_titles: Vec<&str> = reg.iter().map(|c| c.title_key).collect();
        want_titles.sort_unstable();
        assert_eq!(
            got_titles, want_titles,
            "命令标题键集合必须与 presenter 的 title_key 集合逐个相同"
        );

        let mut got_codes: Vec<&str> = ENTRIES
            .iter()
            .map(|e| e.key)
            .filter(|k| k.starts_with("error.MT-"))
            .collect();
        got_codes.sort_unstable();
        let mut want_code_keys: Vec<String> =
            want_codes.iter().map(|c| format!("error.{c}")).collect();
        want_code_keys.sort();
        assert_eq!(
            got_codes, want_code_keys,
            "错误码键集合必须正好是那 13 个 error.MT-*"
        );
    }

    /// 负控制的自检：故意查一个不存在的键，必须拿回键名（证明上面的
    /// `assert_ne!(s, key)` 真的能抓到缺键，而不是恒真）。
    #[test]
    fn test_i18n_missing_key_falls_back_to_key_name() {
        let key = "file.cmd00.title.bogus";
        for &lang in &ALL {
            assert_eq!(t(lang, key), key, "缺键必须回退成键名，供断言捕获");
        }
        assert!(ENTRIES.iter().all(|e| e.key != key));
    }
}
