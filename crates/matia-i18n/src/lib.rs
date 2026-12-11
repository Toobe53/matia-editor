//! 五语言文案（PRD §20）。缺键在**构建期**暴露，不在运行期回退。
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

/// 文案表（骨架：M1 起从 `i18n/*.toml` 生成，键集合必须齐备）。
pub const ENTRIES: &[Entry] = &[
    Entry {
        key: "file.new",
        text: ["新建", "New", "新規", "새로 만들기", "جديد"],
    },
    Entry {
        key: "file.open",
        text: ["打开", "Open", "開く", "열기", "فتح"],
    },
    Entry {
        key: "file.save",
        text: ["保存", "Save", "保存", "저장", "حفظ"],
    },
    Entry {
        key: "file.export.pdf",
        text: [
            "导出 PDF",
            "Export PDF",
            "PDF 書き出し",
            "PDF 내보내기",
            "تصدير PDF",
        ],
    },
    Entry {
        key: "text.bold",
        text: ["加粗", "Bold", "太字", "굵게", "عريض"],
    },
    Entry {
        key: "view.command_palette",
        text: [
            "命令面板",
            "Command palette",
            "コマンドパレット",
            "명령 팔레트",
            "لوحة الأوامر",
        ],
    },
    Entry {
        key: "ai.check_compliance",
        text: [
            "查合规",
            "Check compliance",
            "準拠チェック",
            "규정 검사",
            "فحص الامتثال",
        ],
    },
    Entry {
        key: "err.font_missing",
        text: [
            "字体缺失",
            "Font missing",
            "フォントが見つかりません",
            "글꼴 없음",
            "الخط مفقود",
        ],
    },
];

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
    }

    #[test]
    fn test_i18n_lookup() {
        assert_eq!(t(Lang::ZhHans, "file.new"), "新建");
        assert_eq!(t(Lang::En, "file.new"), "New");
        assert_eq!(t(Lang::En, "no.such.key"), "no.such.key");
        assert!(is_rtl(Lang::Ar));
        assert!(!is_rtl(Lang::ZhHans));
    }
}
