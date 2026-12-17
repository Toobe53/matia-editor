import 'dart:async';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:matia/ffi/native.dart';
import 'package:matia/main.dart' as app;
import 'package:matia/reader/page_view.dart';

import 'editor_workspace_test.dart' show FakeEditorSession;

class _FakeDocument implements MatiaDocument {
  final List<int> requested = <int>[];

  @override
  int get pageCount => 2;

  @override
  MatiaPageFrame renderPage(int page, {int dpi = 96}) {
    requested.add(page);
    return MatiaPageFrame(
      width: 2,
      height: 2,
      rgba: Uint8List.fromList(List<int>.filled(2 * 2 * 4, 255)),
    );
  }

  @override
  void dispose() {}
}

class _DesktopDocument extends _FakeDocument implements MatiaDesktopDocument {
  _DesktopDocument({String text = ''}) : editor = FakeEditorSession(text: text);

  @override
  final FakeEditorSession editor;
  final List<String> exported = [];
  final List<String> exportedDecks = [];
  Completer<void>? pendingExport;
  Completer<void>? pendingDeckExport;
  Object? saveError;
  String? savedPath;
  String? savedText;
  bool disposed = false;

  @override
  void refreshLayout() {}

  @override
  Future<void> saveCopy(String path) async {
    if (saveError case final error?) throw error;
    savedPath = path;
    savedText = (await editor.fetchState()).text;
  }

  @override
  Future<void> exportPdf(String path) async {
    exported.add(path);
    await pendingExport?.future;
  }

  @override
  Future<void> exportMdeck(String path) async {
    exportedDecks.add(path);
    await pendingDeckExport?.future;
  }

  @override
  void dispose() => disposed = true;
}

class _HeadingDocument extends _DesktopDocument
    implements MatiaHeadingPluginDocument {
  final List<bool> grants = [];
  final List<bool> commands = [];
  late Completer<bool> result;
  int refreshes = 0;

  @override
  void setHeadingPluginEnabled(bool enabled) => grants.add(enabled);

  @override
  Future<bool> runHeadingPlugin({bool undo = false}) {
    commands.add(undo);
    result = Completer<bool>();
    return result.future;
  }

  @override
  void refreshLayout() => refreshes++;
}

Future<ui.Image> _syncImage(MatiaPageFrame frame) async {
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder);
  canvas.drawRect(
    const Rect.fromLTWH(0, 0, 1, 1),
    Paint()..color = const Color(0xFFFFFFFF),
  );
  return recorder.endRecording().toImageSync(frame.width, frame.height);
}

void main() {
  test('demo 文档选择支持参数、环境变量与编译配置', () {
    const demo = 'bench/beta-demo/demo.mta';

    expect(
      app.configuredDocumentPath(
        arguments: const <String>['--document=$demo'],
        environment: const <String, String>{'MATIA_DOCUMENT': 'env.mta'},
        compiledPath: 'define.mta',
      ),
      demo,
    );
    expect(
      app.configuredDocumentPath(
        environment: const <String, String>{'MATIA_DOCUMENT': demo},
        compiledPath: 'define.mta',
      ),
      demo,
    );
    expect(
      app.configuredDocumentPath(
        environment: const <String, String>{},
        compiledPath: demo,
      ),
      demo,
    );
  });

  testWidgets('壳按配置打开 demo 并显示 ABI 渲染页', (tester) async {
    const demo = 'bench/beta-demo/demo.mta';
    final doc = _FakeDocument();
    String? openedPath;

    await tester.pumpWidget(
      app.MatiaShellApp(
        documentPath: demo,
        documentOpener: (path) async {
          openedPath = path;
          return doc;
        },
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));

    expect(openedPath, demo);
    expect(doc.requested, <int>[0]);
    expect(find.byType(MatiaReader), findsOneWidget);
  });

  testWidgets('同一会话编辑、保存并重开副本，PDF 和演示包导出失败后可以重试', (tester) async {
    final document = _DesktopDocument();
    final copy = File('中文副本.mta').absolute.path;
    final pdf = File('中文稿.pdf').absolute.path;
    final mdeck = File('Matia演示.mdeck').absolute.path;
    final actions = <app.MatiaFileAction>[];
    _DesktopDocument? reopened;
    await tester.pumpWidget(
      app.MatiaShellApp(
        documentOpener: (path) async {
          if (path == app.defaultDocumentPath) return document;
          expect(path, document.savedPath);
          return reopened = _DesktopDocument(text: document.savedText!);
        },
        pathPicker: (action) async {
          actions.add(action);
          return switch (action) {
            app.MatiaFileAction.open || app.MatiaFileAction.saveCopy => copy,
            app.MatiaFileAction.exportPdf => pdf,
            app.MatiaFileAction.exportMdeck => mdeck,
          };
        },
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    await tester.tap(find.text('编辑正文段落'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('editor-input')), '你好，Matia');
    await tester.tap(find.byKey(const Key('editor-commit')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('matia-ws-publish')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('保存文档副本'));
    await tester.pumpAndSettle();
    expect(document.savedText, '你好，Matia');
    expect(find.textContaining('保存文档副本成功'), findsOneWidget);

    await tester.tap(find.text('打开 .mta'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(document.disposed, isTrue);
    final current = reopened!;
    await tester.tap(find.byKey(const Key('matia-ws-editor')));
    await tester.pump(const Duration(milliseconds: 100));
    await tester.tap(find.text('编辑正文段落'));
    await tester.pumpAndSettle();
    expect(find.text('你好，Matia'), findsOneWidget);
    await tester.tap(find.byKey(const Key('matia-ws-publish')));
    await tester.pumpAndSettle();

    current.pendingExport = Completer<void>();
    final export = find.widgetWithText(FilledButton, '导出 PDF');
    await tester.tap(export);
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(export).onPressed, isNull);
    expect(find.textContaining('导出 PDF中'), findsOneWidget);
    current.pendingExport!.completeError(
      const MatiaAbiException('写入失败', code: 4002),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('MT-4002'), findsOneWidget);
    expect(tester.widget<FilledButton>(export).onPressed, isNotNull);
    current.pendingExport = null;
    await tester.tap(export);
    await tester.pumpAndSettle();
    expect(find.textContaining('导出 PDF成功'), findsOneWidget);
    expect(current.exported, [pdf, pdf]);

    current.pendingDeckExport = Completer<void>();
    final deckExport = find.widgetWithText(FilledButton, '导出演示包');
    await tester.tap(deckExport);
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(deckExport).onPressed, isNull);
    expect(tester.widget<FilledButton>(export).onPressed, isNull);
    expect(find.textContaining('导出演示包中'), findsOneWidget);
    current.pendingDeckExport!.completeError(
      const MatiaAbiException('此文档没有可导出的演示时间轴', code: 8001),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('MT-8001'), findsOneWidget);
    expect(tester.widget<FilledButton>(deckExport).onPressed, isNotNull);
    current.pendingDeckExport = null;
    await tester.tap(deckExport);
    await tester.pumpAndSettle();
    expect(find.textContaining('导出演示包成功'), findsOneWidget);
    expect(current.exportedDecks, [mdeck, mdeck]);
    expect(actions, [
      app.MatiaFileAction.saveCopy,
      app.MatiaFileAction.open,
      app.MatiaFileAction.exportPdf,
      app.MatiaFileAction.exportPdf,
      app.MatiaFileAction.exportMdeck,
      app.MatiaFileAction.exportMdeck,
    ]);
  });

  testWidgets('输入草稿跨预览、工作区和取消换档保留；保存前明确置入且不重复', (tester) async {
    final doc = _DesktopDocument();
    var picks = 0;
    await tester.pumpWidget(
      app.MatiaShellApp(
        documentOpener: (path) async {
          if (path != app.defaultDocumentPath) throw StateError('无法打开');
          return doc;
        },
        pathPicker: (action) async {
          picks++;
          return 'test.mta';
        },
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    Future<void> tap(Finder finder) async {
      await tester.tap(finder);
      await tester.pumpAndSettle();
    }

    final input = find.byKey(const Key('editor-input'));
    await tap(find.text('编辑正文段落'));
    await tester.enterText(input, '还没有点置入');
    // 测试环境异步解码期间进度指示器会持续请求帧；这里验证的是预览切换。
    await tester.tap(find.text('查看排版'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.byType(MatiaReader), findsOneWidget);
    expect(input, findsNothing);
    await tap(find.text('编辑正文段落'));
    expect(tester.widget<TextField>(input).controller!.text, '还没有点置入');
    await tap(find.text('打开 .mta'));
    await tap(find.text('取消'));
    await tap(find.text('打开 .mta'));
    await tap(find.text('继续'));
    expect(doc.disposed, isFalse);
    expect(tester.widget<TextField>(input).controller!.text, '还没有点置入');
    await tap(find.byKey(const Key('matia-ws-publish')));
    await tap(find.text('导出 PDF'));
    await tap(find.text('取消'));
    expect(picks, 2);
    expect(doc.exported, isEmpty);
    await tap(find.byKey(const Key('matia-ws-editor')));
    expect(tester.widget<TextField>(input).controller!.text, '还没有点置入');
    await tap(find.byKey(const Key('matia-ws-publish')));
    await tap(find.text('保存文档副本'));
    await tap(find.text('继续'));
    expect(doc.savedText, '还没有点置入');
    await tap(find.text('保存文档副本'));
    expect(doc.savedText, '还没有点置入');
    expect((await doc.editor.fetchState()).undoDepth, 1);
  });

  testWidgets('退出时取消、取消保存都保留草稿或已置入的改动', (tester) async {
    final doc = _DesktopDocument();
    await tester.pumpWidget(
      app.MatiaShellApp(
        documentOpener: (_) async => doc,
        pathPicker: (_) async => null,
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    await tester.tap(find.text('编辑正文段落'));
    await tester.pumpAndSettle();
    final input = find.byKey(const Key('editor-input'));
    await tester.enterText(input, '今天');
    final exit = tester.binding.handleRequestAppExit();
    await tester.pumpAndSettle();
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    expect(await exit, ui.AppExitResponse.cancel);
    expect(tester.widget<TextField>(input).controller!.text, '今天');
    final save = tester.binding.handleRequestAppExit();
    await tester.pumpAndSettle();
    await tester.tap(find.text('保存副本后退出'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('继续'));
    await tester.pumpAndSettle();
    expect(await save, ui.AppExitResponse.cancel);
    expect((await doc.editor.fetchState()).text, '今天');
    final discard = tester.binding.handleRequestAppExit();
    await tester.pumpAndSettle();
    await tester.tap(find.text('放弃并退出'));
    await tester.pumpAndSettle();
    expect(await discard, ui.AppExitResponse.exit);
  });

  testWidgets('退出保存失败后仍看到正文和原因，重试成功只置入一次', (tester) async {
    final doc = _DesktopDocument(text: '已经写下')
      ..saveError = const MatiaAbiException('生成文档副本失败', code: 1002);
    await tester.pumpWidget(
      app.MatiaShellApp(
        documentOpener: (_) async => doc,
        pathPicker: (_) async => 'retry.mta',
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    Future<void> tap(String text) async {
      await tester.tap(find.text(text));
      await tester.pumpAndSettle();
    }

    await tap('编辑正文段落');
    await tester.enterText(find.byKey(const Key('editor-input')), '的草稿🍃');
    final failed = tester.binding.handleRequestAppExit();
    await tester.pumpAndSettle();
    await tap('保存副本后退出');
    await tap('继续');
    expect(await failed, ui.AppExitResponse.cancel);
    expect(doc.disposed, isFalse);
    expect(doc.savedPath, isNull);
    expect(find.text('已经写下的草稿🍃'), findsOneWidget);
    expect(find.textContaining('MT-1002'), findsOneWidget);
    expect(find.textContaining('保留'), findsOneWidget);

    doc.saveError = null;
    final retry = tester.binding.handleRequestAppExit();
    await tester.pumpAndSettle();
    await tap('保存副本后退出');
    expect(await retry, ui.AppExitResponse.exit);
    expect(doc.savedText, '已经写下的草稿🍃');
    expect((await doc.editor.fetchState()).undoDepth, 1);
  });

  testWidgets('标题插件需授权，失败后可重试，成功与撤销刷新页面', (tester) async {
    final document = _HeadingDocument();
    await tester.pumpWidget(
      app.MatiaShellApp(documentOpener: (_) async => document),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    final plugin = find.byKey(const Key('matia-ws-plugin'));
    final writing = find.byKey(const Key('matia-ws-editor'));
    await tester.tap(plugin);
    await tester.pumpAndSettle();
    final enable = find.widgetWithText(OutlinedButton, '启用标题插件');
    final prefix = find.widgetWithText(FilledButton, '添加标题前缀');
    final undo = find.widgetWithText(OutlinedButton, '撤销标题修改');
    expect(tester.widget<FilledButton>(prefix).onPressed, isNull);
    expect(document.grants, isEmpty);

    await tester.tap(enable);
    await tester.pumpAndSettle();
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    expect(document.grants, isEmpty);
    await tester.tap(enable);
    await tester.pumpAndSettle();
    await tester.tap(find.text('继续'));
    await tester.pumpAndSettle();
    expect(document.grants, [true]);

    await tester.tap(prefix);
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(prefix).onPressed, isNull);
    expect(find.text('正在运行标题插件…'), findsOneWidget);
    document.result.completeError(const MatiaAbiException('运行失败', code: 7005));
    await tester.pumpAndSettle();
    expect(find.textContaining('MT-7005'), findsOneWidget);
    expect(document.refreshes, 0);
    expect(tester.widget<OutlinedButton>(undo).onPressed, isNull);

    await tester.tap(prefix);
    await tester.pumpAndSettle();
    await tester.tap(writing);
    await tester.pump();
    final requests = document.requested.length;
    document.result.complete(true);
    await tester.pump();
    expect(document.refreshes, 1);
    expect(document.requested.length, greaterThan(requests));
    await tester.tap(plugin);
    await tester.pumpAndSettle();
    await tester.tap(undo);
    await tester.pumpAndSettle();
    document.result.complete(true);
    await tester.pumpAndSettle();
    expect(document.commands, [false, false, true]);
    expect(document.refreshes, 2);
    expect(find.text('已撤销标题修改'), findsOneWidget);
    expect(tester.widget<OutlinedButton>(undo).onPressed, isNull);
  });

  testWidgets('reader 显示第一页并可翻页', (tester) async {
    final doc = _FakeDocument();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: MatiaReader(document: doc, decoder: _syncImage),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(doc.requested, <int>[0]);
    expect(find.text('第 1 / 2 页'), findsOneWidget);
    expect(find.byKey(const Key('matia-page-image')), findsOneWidget);

    await tester.tap(find.byKey(const Key('matia-next-page')));
    await tester.pumpAndSettle();

    expect(doc.requested, <int>[0, 1]);
    expect(find.text('第 2 / 2 页'), findsOneWidget);
    expect(find.byKey(const Key('matia-prev-page')), findsOneWidget);
  });
}
