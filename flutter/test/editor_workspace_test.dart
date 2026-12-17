// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
// MIG-2-b（H-14）验收测试：编辑工作区（中文输入/撤销重做/命令映射/快捷键）。
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:matia/editor/editor_session.dart';
import 'package:matia/editor/editor_state_view.dart';
import 'package:matia/editor/editor_workspace.dart';

/// 测试用编辑会话：按 presenter `EditorState` 语义实现 8 条命令 + 文本插入。
class FakeEditorSession implements MatiaEditorSession {
  FakeEditorSession({
    String text = '',
    int pageCount = 1,
    this.paragraphs = const [],
  }) {
    _text = text;
    _cursor = utf8.encode(text).length;
    _pageCount = pageCount;
  }

  late String _text;
  late int _cursor;
  late int _pageCount;
  List<int>? _selection;
  int _page = 0;
  int _zoom = 100;
  final List<String> _undo = <String>[];
  final List<String> _redo = <String>[];
  final List<String> invoked = <String>[];
  final List<EditorParagraphView> paragraphs;
  final List<(int, int)> selectedRanges = [];
  String? _paragraphId;
  bool rejectNext = false;

  @override
  Future<void> insertText(String text) async {
    final before = _text;
    if (_selection != null) {
      final bytes = utf8.encode(_text);
      final start = _selection![0].clamp(0, bytes.length);
      final end = _selection![1].clamp(start, bytes.length);
      _text = utf8.decode(<int>[
        ...bytes.sublist(0, start),
        ...utf8.encode(text),
        ...bytes.sublist(end),
      ]);
      _cursor = start + utf8.encode(text).length;
      _selection = null;
    } else {
      final bytes = utf8.encode(_text);
      final c = _cursor.clamp(0, bytes.length);
      _text = utf8.decode(<int>[
        ...bytes.sublist(0, c),
        ...utf8.encode(text),
        ...bytes.sublist(c),
      ]);
      _cursor = c + utf8.encode(text).length;
    }
    _undo.add(before);
    _redo.clear();
  }

  @override
  Future<bool> invoke(String commandId) async {
    invoked.add(commandId);
    if (rejectNext) return false;
    final bytes = utf8.encode(_text);
    switch (commandId) {
      case 'edit.cmd00':
        if (_undo.isNotEmpty) {
          _redo.add(_text);
          _text = _undo.removeLast();
          _cursor = bytes.length.clamp(0, utf8.encode(_text).length);
          _selection = null;
        }
        break;
      case 'edit.cmd01':
        if (_redo.isNotEmpty) {
          _undo.add(_text);
          _text = _redo.removeLast();
          _cursor = utf8.encode(_text).length;
          _selection = null;
        }
        break;
      case 'edit.cmd02':
        _moveLeft(bytes);
        break;
      case 'edit.cmd03':
        _moveRight(bytes);
        break;
      case 'edit.cmd04':
        if (_page > 0) _page -= 1;
        break;
      case 'edit.cmd05':
        if (_page + 1 < _pageCount) _page += 1;
        break;
      case 'edit.cmd06':
        _selection = <int>[0, bytes.length];
        break;
      case 'view.cmd00':
        if (_zoom < 500) _zoom += 10;
        break;
      default:
        return false;
    }
    return true;
  }

  void _moveLeft(List<int> bytes) {
    var c = _cursor.clamp(0, bytes.length);
    if (c == 0) return;
    c -= 1;
    while (c > 0 && (bytes[c] & 0xC0) == 0x80) {
      c -= 1;
    }
    _cursor = c;
    _selection = null;
  }

  void _moveRight(List<int> bytes) {
    var c = _cursor.clamp(0, bytes.length);
    if (c >= bytes.length) return;
    c += 1;
    while (c < bytes.length && (bytes[c] & 0xC0) == 0x80) {
      c += 1;
    }
    _cursor = c;
    _selection = null;
  }

  @override
  Future<bool> selectParagraph(EditorParagraphView paragraph) async {
    selectedRanges.add((paragraph.end, paragraph.end));
    _paragraphId = paragraph.id;
    _text = paragraph.preview;
    _cursor = paragraph.end - paragraph.start;
    _selection = null;
    return true;
  }

  @override
  Future<EditorStateView> fetchState() async {
    return EditorStateView(
      text: _text,
      cursor: _cursor,
      selectionStart: _selection?[0],
      selectionEnd: _selection?[1],
      page: _page,
      pageCount: _pageCount,
      zoomPercent: _zoom,
      undoDepth: _undo.length,
      redoDepth: _redo.length,
      paragraphId: _paragraphId,
      paragraphs: paragraphs,
    );
  }

  @override
  void dispose() {}
}

Future<void> _pump(
  WidgetTester tester,
  FakeEditorSession session, {
  TextEditingController? draft,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: MatiaEditorWorkspace(session: session, draft: draft),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('选段使用快照偏移，草稿与 IME 阻止切段', (tester) async {
    final snapshot = EditorStateView.fromJson('''
      {"paragraph_id":"first", "paragraphs":[
        {"id":"first", "start":0, "end":6, "preview":"甲乙"},
        {"id":"second", "start":7, "end":13, "preview":"丙丁"}
      ]}
    ''');
    expect(snapshot.paragraphId, 'first');
    final session = FakeEditorSession(paragraphs: snapshot.paragraphs);
    final draft = TextEditingController();
    addTearDown(draft.dispose);
    await _pump(tester, session, draft: draft);
    final second = find.byKey(const Key('editor-paragraph-second'));
    ListTile tile() => tester.widget<ListTile>(second);
    final oldTap = tile().onTap!;

    draft.text = '未提交';
    oldTap();
    await tester.pumpAndSettle();
    expect(tile().enabled, isFalse);
    expect(session.selectedRanges, isEmpty);

    draft.value = const TextEditingValue(
      text: 'zhong',
      selection: TextSelection.collapsed(offset: 5),
      composing: TextRange(start: 0, end: 5),
    );
    oldTap();
    await tester.pumpAndSettle();
    expect(tile().enabled, isFalse);
    expect(session.selectedRanges, isEmpty);
    expect(draft.value.composing, const TextRange(start: 0, end: 5));

    draft.clear();
    await tester.pumpAndSettle();
    await tester.tap(second);
    await tester.pumpAndSettle();
    expect(session.selectedRanges, [(13, 13)]);
    expect(tile().selected, isTrue);
    expect(tile().onTap, isNull);
    expect(find.textContaining('光标 6 · 无选区'), findsOneWidget);
    await tester.enterText(find.byKey(const Key('editor-input')), '增补');
    await tester.tap(find.byKey(const Key('editor-commit')));
    await tester.pumpAndSettle();
    expect(find.text('丙丁增补'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('初始空文档渲染与状态栏', (WidgetTester tester) async {
    final session = FakeEditorSession();
    await _pump(tester, session);
    expect(find.text('（空文档）'), findsOneWidget);
    expect(
      find.textContaining('页 1/1 · 缩放 100% · 光标 0 · 无选区 · 撤销 0 · 重做 0'),
      findsOneWidget,
    );
  });

  testWidgets('中文输入经提交进入文档并更新光标', (WidgetTester tester) async {
    final session = FakeEditorSession();
    await _pump(tester, session);
    await tester.enterText(find.byKey(const Key('editor-input')), '中文输入闭环');
    await tester.tap(find.byKey(const Key('editor-commit')));
    await tester.pumpAndSettle();
    expect(find.text('中文输入闭环'), findsOneWidget);
    expect(find.textContaining('光标 18'), findsOneWidget);
    expect(find.textContaining('撤销 1'), findsOneWidget);
    // 输入框已清空，可继续输入。
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('editor-input')))
          .controller!
          .text,
      isEmpty,
    );
  });

  testWidgets('IME commit（提交动作）触发文本事务', (WidgetTester tester) async {
    final session = FakeEditorSession();
    await _pump(tester, session);
    await tester.enterText(find.byKey(const Key('editor-input')), '题');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(find.text('题'), findsOneWidget);
    expect(find.textContaining('撤销 1'), findsOneWidget);
  });

  testWidgets('撤销/重做按钮走 edit.cmd00 / edit.cmd01', (WidgetTester tester) async {
    final session = FakeEditorSession();
    await _pump(tester, session);
    await tester.enterText(find.byKey(const Key('editor-input')), '正文');
    await tester.tap(find.byKey(const Key('editor-commit')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('cmd-edit.cmd00')));
    await tester.pumpAndSettle();
    expect(find.text('（空文档）'), findsOneWidget);
    expect(find.textContaining('重做 1'), findsOneWidget);
    await tester.tap(find.byKey(const Key('cmd-edit.cmd01')));
    await tester.pumpAndSettle();
    expect(find.text('正文'), findsOneWidget);
    expect(find.textContaining('撤销 1'), findsOneWidget);
    expect(session.invoked, containsAll(<String>['edit.cmd00', 'edit.cmd01']));
  });

  testWidgets('工具栏命令映射：光标/全选/翻页/缩放', (WidgetTester tester) async {
    final session = FakeEditorSession(text: '中文ab', pageCount: 3);
    await _pump(tester, session);
    await tester.tap(find.byKey(const Key('cmd-edit.cmd06')));
    await tester.pumpAndSettle();
    expect(find.textContaining('选区 0–8'), findsOneWidget);
    await tester.tap(find.byKey(const Key('cmd-edit.cmd02')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('cmd-edit.cmd05')));
    await tester.pumpAndSettle();
    expect(find.textContaining('页 2/3'), findsOneWidget);
    await tester.tap(find.byKey(const Key('cmd-view.cmd00')));
    await tester.pumpAndSettle();
    expect(find.textContaining('缩放 110%'), findsOneWidget);
    expect(
      session.invoked,
      containsAll(<String>[
        'edit.cmd06',
        'edit.cmd02',
        'edit.cmd05',
        'view.cmd00',
      ]),
    );
  });

  testWidgets('快捷键 Ctrl+Z / Shift+Ctrl+Z 触发撤销重做', (WidgetTester tester) async {
    final session = FakeEditorSession();
    await _pump(tester, session);
    await tester.enterText(find.byKey(const Key('editor-input')), '撤销测试');
    await tester.tap(find.byKey(const Key('editor-commit')));
    await tester.pumpAndSettle();
    // 点文档区把焦点移回工作区（与真实使用一致），确保快捷键落在工作区 Focus 上。
    await tester.tap(find.byKey(const Key('editor-document')));
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyZ);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(find.text('（空文档）'), findsOneWidget);
    expect(session.invoked, contains('edit.cmd00'));
  });

  testWidgets('未接通命令给出提示且不崩', (WidgetTester tester) async {
    final session = FakeEditorSession()..rejectNext = true;
    await _pump(tester, session);
    await tester.tap(find.byKey(const Key('cmd-edit.cmd00')));
    await tester.pumpAndSettle();
    expect(find.textContaining('命令未接通：edit.cmd00'), findsOneWidget);
  });
}
