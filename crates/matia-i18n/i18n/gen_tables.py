#!/usr/bin/env python3
"""生成 crates/matia-i18n/i18n/{zh-Hans,en,ja,ko,ar}.toml（A-03）。

为什么用脚本而不是手抄：
  230 条命令标题 = 14 个分组 × 组内序号，键严格由 `matia-presenter::commands` 的
  `GROUPS` 派生（`{group}.cmd{NN:02}.title`）。手抄 1150 行必然漂移。

命令语义从哪来：
  `commands.rs::registry()` 里的命令 **没有** 独立语义，id 就是 `{group}.cmdNN`，
  只有分组名的含义是真实的（PRD §12.3）。所以标题按「分组名 + 组内序号」给出，
  不编造「新建文档」这类语库里不存在的动作名；`matia-core::error` 的 13 个错误码
  文案则逐条取自 `crates/matia-core/src/error.rs` 的枚举文档注释（真实语义）。

格式（build.rs 用 std 解析这个子集，同时它也是合法 TOML）：
    "key" = "value"      # 一行一条；# 开头为注释；转义仅 \\ \" \\n \\t

用法：python3 crates/matia-i18n/i18n/gen_tables.py
"""
from __future__ import annotations

import pathlib

HERE = pathlib.Path(__file__).resolve().parent

# 与 crates/matia-presenter/src/commands.rs 的 GROUPS 逐项相同（顺序也相同）。
GROUPS = [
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
]
assert sum(n for _, n in GROUPS) == 230

# 分组名：中文用正式表述，其余四种用简洁 UI 术语。
GROUP_NAME = {
    #        zh-Hans      en                 ja                        ko                  ar
    "file":     ("文件",       "File",             "ファイル",                "파일",             "الملف"),
    "edit":     ("编辑",       "Edit",             "編集",                   "편집",             "التحرير"),
    "text":     ("文本",       "Text",             "テキスト",                "텍스트",           "النص"),
    "para":     ("段落",       "Paragraph",        "段落",                   "단락",             "الفقرة"),
    "insert":   ("插入",       "Insert",           "挿入",                   "삽입",             "الإدراج"),
    "table":    ("表格",       "Table",            "表",                     "표",               "الجدول"),
    "exercise": ("题库",       "Exercise bank",    "問題バンク",              "문제 은행",        "بنك الأسئلة"),
    "graphics": ("图形",       "Graphics",         "図形",                   "도형",             "الرسومات"),
    "style":    ("样式与模板", "Styles and templates", "スタイルとテンプレート", "스타일 및 템플릿", "الأنماط والقوالب"),
    "view":     ("视图",       "View",             "表示",                   "보기",             "العرض"),
    "window":   ("窗口",       "Window",           "ウィンドウ",              "창",               "النافذة"),
    "ai":       ("AI",         "AI",               "AI",                     "AI",               "الذكاء الاصطناعي"),
    "version":  ("版本",       "Version",          "バージョン",              "버전",             "الإصدار"),
    "help":     ("帮助",       "Help",             "ヘルプ",                  "도움말",           "التعليمات"),
}

# 一条命令标题的排版：{g} = 分组名，{n} = 命令表里的两位序号（与 id 后缀逐字相同）。
TITLE = [
    "{g}命令 {n}",              # zh-Hans
    "{g} command {n}",         # en
    "{g}コマンド {n}",          # ja
    "{g} 명령 {n}",             # ko
    "أمر {g} {n}",             # ar
]

# 13 个错误码：语义取自 crates/matia-core/src/error.rs 的枚举文档注释（不得编造）。
ERRORS = {
    "MT-1001": ("无法读取文件：路径错误或无访问权限",
                "Cannot read the file: wrong path or no access permission",
                "ファイルを読み込めません。パスが正しくないか、アクセス権がありません",
                "파일을 읽을 수 없습니다. 경로가 잘못되었거나 접근 권한이 없습니다",
                "تعذّرت قراءة الملف: المسار خاطئ أو لا توجد صلاحية وصول"),
    "MT-1002": ("文档格式错误：不是合法的 .mta 文件",
                "Malformed document: not a valid .mta file",
                "文書の形式が正しくありません。有効な .mta ファイルではありません",
                "문서 형식이 잘못되었습니다. 올바른 .mta 파일이 아닙니다",
                "صيغة المستند غير صحيحة: ليس ملف .mta صالحًا"),
    "MT-1003": ("文档版本不支持：过新，或早于当前支持的版本范围",
                "Unsupported document version: too new, or older than the supported range",
                "対応していない文書バージョンです。新しすぎるか、対応範囲より古いバージョンです",
                "지원하지 않는 문서 버전입니다. 너무 새롭거나 지원 범위보다 오래되었습니다",
                "إصدار المستند غير مدعوم: أحدث من اللازم أو أقدم من النطاق المدعوم"),
    "MT-1004": ("文档容器损坏：压缩包条目缺失或校验失败",
                "Corrupted document container: missing archive entry or checksum mismatch",
                "文書コンテナが破損しています。アーカイブの項目欠落またはチェックサム不一致です",
                "문서 컨테이너가 손상되었습니다. 압축 항목 누락 또는 체크섬 불일치입니다",
                "حاوية المستند تالفة: عنصر أرشيف مفقود أو فشل التحقق"),
    "MT-1005": ("文档要求了本版本不支持的特性（已拒绝打开，不会静默丢掉内容）",
                "The document requires a feature this version does not support",
                "このバージョンが対応していない機能を文書が要求しています",
                "이 버전이 지원하지 않는 기능을 문서가 요구합니다",
                "المستند يتطلب ميزة لا يدعمها هذا الإصدار"),
    "MT-2001": ("找不到可用的断点：段落无法排入给定栏宽",
                "No valid breakpoint found: the paragraph does not fit the given column width",
                "改行位置が見つかりません。段落を与えられた段幅に収められません",
                "사용 가능한 줄바꿈 지점이 없습니다. 단락을 주어진 단 폭에 넣을 수 없습니다",
                "لم يُعثر على نقطة فاصل صالحة: لا تتسع الفقرة لعرض العمود المحدد"),
    "MT-2002": ("版心高度不足：放不下一行",
                "Page text area too short to hold a single line",
                "版面の高さが足りません。1 行も収まりません",
                "판면 높이가 부족하여 한 줄도 들어가지 않습니다",
                "ارتفاع منطقة النص غير كافٍ لسطر واحد"),
    "MT-2003": ("单个块超过一整页：表格或图片过大",
                "A single block exceeds one page: table or image too large",
                "1 つのブロックが 1 ページを超えています。表または画像が大きすぎます",
                "단일 블록이 한 페이지를 넘습니다. 표나 그림이 너무 큽니다",
                "كتلة واحدة تتجاوز صفحة كاملة: الجدول أو الصورة كبيرة جدًا"),
    "MT-3001": ("字体文件无法读取或解析失败",
                "Font file cannot be read or failed to parse",
                "フォントファイルを読み込めないか、解析に失敗しました",
                "글꼴 파일을 읽을 수 없거나 해석에 실패했습니다",
                "تعذّرت قراءة ملف الخط أو فشل تحليله"),
    "MT-3002": ("字体缺少必需的表：cmap 或 hmtx",
                "Font is missing a required table: cmap or hmtx",
                "フォントに必須テーブル（cmap または hmtx）がありません",
                "글꼴에 필수 테이블(cmap 또는 hmtx)이 없습니다",
                "الخط ينقصه جدول مطلوب: cmap أو hmtx"),
    "MT-3003": ("文档用到了字体里不存在的字形",
                "The document uses a glyph that the font does not contain",
                "文書がフォントに存在しない字形を使用しています",
                "문서가 글꼴에 없는 글리프를 사용합니다",
                "يستخدم المستند محرفًا غير موجود في الخط"),
    "MT-4001": ("目标格式无法表达文档的某项特性",
                "The target format cannot represent a feature used by the document",
                "出力形式が文書の一部の機能に対応していません",
                "대상 형식이 문서의 일부 기능을 표현할 수 없습니다",
                "الصيغة الهدف لا تدعم إحدى خصائص المستند"),
    "MT-4002": ("写出失败：磁盘已满或无写入权限",
                "Write failed: disk full or no write permission",
                "書き出しに失敗しました。ディスク容量不足または書き込み権限がありません",
                "쓰기에 실패했습니다. 디스크가 가득 찼거나 쓰기 권한이 없습니다",
                "فشلت الكتابة: القرص ممتلئ أو لا توجد صلاحية كتابة"),
    "MT-5001": ("内部不变量被破坏（程序缺陷）",
                "Internal invariant violated (a bug)",
                "内部不変条件が破られました（不具合）",
                "내부 불변 조건이 깨졌습니다(버그)",
                "تم خرق ثابت داخلي (خلل برمجي)"),
}

# 错误分类：matia-core 的 Code::category_key() 返回这 5 个键。
ERROR_CATS = {
    "error.cat.doc": ("文档读写", "Document I/O", "文書の読み書き", "문서 입출력", "إدخال المستند وإخراجه"),
    "error.cat.layout": ("排版", "Typesetting", "組版", "조판", "التنضيد"),
    "error.cat.font": ("字体", "Fonts", "フォント", "글꼴", "الخطوط"),
    "error.cat.export": ("导出", "Export", "書き出し", "내보내기", "التصدير"),
    "error.cat.internal": ("内部错误", "Internal error", "内部エラー", "내부 오류", "خطأ داخلي"),
    # T-067/R-42③：插件错误分类（`PluginErrorCode::category_key` 使用）
    "error.cat.plugin": ("插件", "Plugins", "プラグイン", "플러그인", "الإضافات"),
}

# M0 已有的 8 条壳层键：值保持原样（test_i18n_lookup 钉住了 file.new）。
SHELL = {
    "file.new": ("新建", "New", "新規", "새로 만들기", "جديد"),
    "file.open": ("打开", "Open", "開く", "열기", "فتح"),
    "file.save": ("保存", "Save", "保存", "저장", "حفظ"),
    "file.export.pdf": ("导出 PDF", "Export PDF", "PDF 書き出し", "PDF 내보내기", "تصدير PDF"),
    "text.bold": ("加粗", "Bold", "太字", "굵게", "عريض"),
    "view.command_palette": ("命令面板", "Command palette", "コマンドパレット", "명령 팔레트", "لوحة الأوامر"),
    "ai.check_compliance": ("查合规", "Check compliance", "準拠チェック", "규정 검사", "فحص الامتثال"),
    "err.font_missing": ("字体缺失", "Font missing", "フォントが見つかりません", "글꼴 없음", "الخط مفقود"),
}

LANGS = ["zh-Hans", "en", "ja", "ko", "ar"]
LANG_LABEL = ["简体中文", "English", "日本語", "한국어", "العربية（RTL）"]


def esc(s: str) -> str:
    """TOML 基本字符串转义（只覆盖 build.rs 支持的四种）。"""
    out = []
    for ch in s:
        if ch == "\\":
            out.append("\\\\")
        elif ch == '"':
            out.append('\\"')
        elif ch == "\n":
            out.append("\\n")
        elif ch == "\t":
            out.append("\\t")
        else:
            out.append(ch)
    return "".join(out)


def rows():
    """(section_comment, [(key, (5 种语言的文本))]) —— 顺序 = build.rs 的必需集顺序。"""
    cmd = []
    for group, n in GROUPS:
        for i in range(n):
            key = f"{group}.cmd{i:02}.title"
            vals = tuple(TITLE[li].format(g=GROUP_NAME[group][li], n=f"{i:02}") for li in range(5))
            cmd.append((key, vals))
    errs = [(f"error.{code}", ERRORS[code]) for code in ERRORS]
    cats = [(k, ERROR_CATS[k]) for k in ERROR_CATS]
    shell = [(k, SHELL[k]) for k in SHELL]
    return [
        ("命令标题（230 条；键由 matia-presenter::commands 的 GROUPS 派生）", cmd),
        (f"错误码（{len(ERRORS)} 条；编号与语义见 crates/matia-core/src/error.rs）", errs),
        (f"错误分类（{len(ERROR_CATS)} 条；matia-core 的 Code::category_key / matia-plugin 的 PluginErrorCode::category_key 使用）", cats),
        (f"界面壳文案（{len(SHELL)} 条；M0 既有键，勿删）", shell),
    ]


def main() -> int:
    sections = rows()
    total = sum(len(items) for _, items in sections)
    for li, lang in enumerate(LANGS):
        lines = [
            f"# Matia 五语言文案 — {lang}（{LANG_LABEL[li]}）",
            "#",
            "# 由 i18n/gen_tables.py 生成；手改可以，但必须五份语言表同步改键。",
            "# 格式：\"key\" = \"value\"，一行一条，# 开头为注释；转义仅 \\\\ \\\" \\n \\t。",
            "# 任一语言缺任一必需键 → build.rs 直接失败 → 编译失败（不是运行期回退）。",
            f"# 键数：{total}（230 命令标题 + {len(ERRORS)} 错误码 + {len(ERROR_CATS)} 错误分类 + {len(SHELL)} 壳文案）",
            "",
        ]
        for title, items in sections:
            lines.append(f"# ---- {title} ----")
            for key, vals in items:
                lines.append(f'"{key}" = "{esc(vals[li])}"')
            lines.append("")
        path = HERE / f"{lang}.toml"
        path.write_text("\n".join(lines), encoding="utf-8")
        print(f"{path.name}: {total} 键")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
