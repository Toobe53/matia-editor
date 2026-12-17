// MIG-2-b（H-14）：编辑态快照的显示层视图模型。
//
// 数据来自 `matia_command_state` 的 JSON；这里只做字段解码与展示，不计算任何文档状态（H5）。
import 'dart:convert';

/// 可编辑段落及 Rust 提供的文档级 UTF-8 字节范围。
class EditorParagraphView {
  const EditorParagraphView({
    required this.id,
    required this.start,
    required this.end,
    required this.preview,
  });

  final String id;
  final int start;
  final int end;
  final String preview;

  factory EditorParagraphView.fromJson(Map<String, dynamic> map) {
    return EditorParagraphView(
      id: map['id'] as String,
      start: map['start'] as int,
      end: map['end'] as int,
      preview: map['preview'] as String,
    );
  }
}

/// 编辑态快照（由 presenter 生成、经 ABI 返回）。
class EditorStateView {
  const EditorStateView({
    required this.text,
    required this.cursor,
    required this.selectionStart,
    required this.selectionEnd,
    required this.page,
    required this.pageCount,
    required this.zoomPercent,
    required this.undoDepth,
    required this.redoDepth,
    this.paragraphId,
    this.paragraphs = const [],
  });

  final String text;

  /// 光标（UTF-8 字节偏移，presenter 定义）。
  final int cursor;

  /// 选区（字节偏移，null = 无选区）。
  final int? selectionStart;
  final int? selectionEnd;

  final int page;
  final int pageCount;
  final int zoomPercent;
  final int undoDepth;
  final int redoDepth;
  final String? paragraphId;
  final List<EditorParagraphView> paragraphs;

  static const EditorStateView empty = EditorStateView(
    text: '',
    cursor: 0,
    selectionStart: null,
    selectionEnd: null,
    page: 0,
    pageCount: 1,
    zoomPercent: 100,
    undoDepth: 0,
    redoDepth: 0,
  );

  bool get hasSelection => selectionStart != null && selectionEnd != null;

  /// 解析 `matia_command_state` 的 JSON 快照。
  factory EditorStateView.fromJson(String jsonText) {
    final map = jsonDecode(jsonText) as Map<String, dynamic>;
    final sel = map['selection'];
    List<int>? selPair;
    if (sel is List && sel.length == 2) {
      selPair = [sel[0] as int, sel[1] as int];
    }
    return EditorStateView(
      text: (map['text'] as String?) ?? '',
      cursor: (map['cursor'] as int?) ?? 0,
      selectionStart: selPair?[0],
      selectionEnd: selPair?[1],
      page: (map['page'] as int?) ?? 0,
      pageCount: (map['page_count'] as int?) ?? 1,
      zoomPercent: (map['zoom_percent'] as int?) ?? 100,
      undoDepth: (map['undo_depth'] as int?) ?? 0,
      redoDepth: (map['redo_depth'] as int?) ?? 0,
      paragraphId: map['paragraph_id'] as String?,
      paragraphs: List.unmodifiable(
        (map['paragraphs'] as List? ?? const []).map(
          (p) => EditorParagraphView.fromJson(p as Map<String, dynamic>),
        ),
      ),
    );
  }

  /// 调试/测试用的稳定字符串表示。
  @override
  String toString() =>
      'EditorStateView(text=$text, cursor=$cursor, sel=[$selectionStart,$selectionEnd], '
      'page=$page/$pageCount, zoom=$zoomPercent, undo=$undoDepth, redo=$redoDepth)';
}
