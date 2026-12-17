import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:matia/ffi/native.dart';
import 'package:matia/reader/page_view.dart';

class _FakeDocument implements MatiaOutlinedDocument {
  _FakeDocument({this.pageCount = 3});

  @override
  final int pageCount;

  final List<int> requested = <int>[];
  List<ReaderOutlineEntry> outline = const [];

  @override
  List<ReaderOutlineEntry> readOutline() => outline;

  @override
  MatiaPageFrame renderPage(int page, {int dpi = 96}) {
    requested.add(page);
    return MatiaPageFrame(
      width: 4,
      height: 4,
      rgba: Uint8List.fromList(List<int>.filled(4 * 4 * 4, 255)),
    );
  }

  @override
  void dispose() {}
}

ui.Image _makeImage(int width, int height) {
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder);
  canvas.drawRect(
    Rect.fromLTWH(0, 0, width.toDouble(), height.toDouble()),
    Paint()..color = const Color(0xFFFFFFFF),
  );
  return recorder.endRecording().toImageSync(width, height);
}

Future<ui.Image> _syncImage(MatiaPageFrame frame) async =>
    _makeImage(frame.width, frame.height);

Widget _app(MatiaDocument document, {FrameDecoder decoder = _syncImage}) {
  return MaterialApp(
    home: Scaffold(
      body: MatiaReader(document: document, decoder: decoder),
    ),
  );
}

void main() {
  testWidgets('翻页按钮与页码：上一页/下一页及边界', (tester) async {
    final doc = _FakeDocument(pageCount: 3);
    await tester.pumpWidget(_app(doc));
    await tester.pumpAndSettle();

    expect(find.text('第 1 / 3 页'), findsOneWidget);
    expect(
      tester
          .widget<IconButton>(find.byKey(const Key('matia-prev-page')))
          .onPressed,
      isNull,
    );
    expect(find.byKey(const Key('matia-page-image')), findsOneWidget);

    await tester.tap(find.byKey(const Key('matia-next-page')));
    await tester.pumpAndSettle();
    expect(find.text('第 2 / 3 页'), findsOneWidget);
    expect(doc.requested, <int>[0, 1]);

    await tester.tap(find.byKey(const Key('matia-next-page')));
    await tester.pumpAndSettle();
    expect(find.text('第 3 / 3 页'), findsOneWidget);
    expect(
      tester
          .widget<IconButton>(find.byKey(const Key('matia-next-page')))
          .onPressed,
      isNull,
    );

    await tester.tap(find.byKey(const Key('matia-prev-page')));
    await tester.pumpAndSettle();
    expect(find.text('第 2 / 3 页'), findsOneWidget);
    expect(doc.requested, <int>[0, 1, 2, 1]);
  });

  testWidgets('键盘快捷键：左右箭头与 PageUp/PageDown', (tester) async {
    final doc = _FakeDocument(pageCount: 4);
    await tester.pumpWidget(_app(doc));
    await tester.pumpAndSettle();
    expect(find.text('第 1 / 4 页'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    expect(find.text('第 2 / 4 页'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.pageDown);
    await tester.pumpAndSettle();
    expect(find.text('第 3 / 4 页'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await tester.pumpAndSettle();
    expect(find.text('第 2 / 4 页'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.pageUp);
    await tester.pumpAndSettle();
    expect(find.text('第 1 / 4 页'), findsOneWidget);
    expect(doc.requested, <int>[0, 1, 2, 1, 0]);
  });

  testWidgets('缩放三档：适配/100%/200% 只改显示层', (tester) async {
    final doc = _FakeDocument(pageCount: 2);
    await tester.pumpWidget(_app(doc));
    await tester.pumpAndSettle();

    RawImage image() =>
        tester.widget<RawImage>(find.byKey(const Key('matia-page-image')));
    expect(image().fit, BoxFit.contain);
    expect(image().width, isNull);

    await tester.tap(find.byKey(const Key('matia-zoom-100')));
    await tester.pumpAndSettle();
    expect(image().width, 4.0);
    expect(image().height, 4.0);

    await tester.tap(find.byKey(const Key('matia-zoom-200')));
    await tester.pumpAndSettle();
    expect(image().width, 8.0);
    expect(image().height, 8.0);

    await tester.tap(find.byKey(const Key('matia-zoom-fit')));
    await tester.pumpAndSettle();
    expect(image().fit, BoxFit.contain);
    expect(image().width, isNull);
    expect(doc.requested, <int>[0]);
  });

  testWidgets('目录从当前文档读取，跨页跳转且重新打开后刷新', (tester) async {
    final doc = _FakeDocument(pageCount: 4)
      ..outline = const [
        ReaderOutlineEntry(title: '第一章', page: 0),
        ReaderOutlineEntry(title: '第二章', page: 2),
      ];
    await tester.pumpWidget(_app(doc));
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const Key('matia-outline-button')));
    await tester.pumpAndSettle();
    expect(find.text('目录'), findsOneWidget);
    expect(find.text('第一章'), findsOneWidget);
    expect(find.text('第二章'), findsOneWidget);

    await tester.tap(find.byKey(const Key('matia-outline-entry-1')));
    await tester.pumpAndSettle();
    expect(find.text('第 3 / 4 页'), findsOneWidget);
    expect(doc.requested.last, 2);
    expect(find.text('第一章'), findsNothing);

    doc.outline = const [ReaderOutlineEntry(title: '重排后的标题', page: 1)];
    await tester.tap(find.byKey(const Key('matia-outline-button')));
    await tester.pumpAndSettle();
    expect(find.text('第二章'), findsNothing);
    expect(find.text('重排后的标题'), findsOneWidget);
    await tester.tap(find.byKey(const Key('matia-outline-entry-0')));
    await tester.pumpAndSettle();
    expect(find.text('第 2 / 4 页'), findsOneWidget);
    expect(doc.requested.last, 1);

    final reopened = _FakeDocument(pageCount: 3)
      ..outline = const [ReaderOutlineEntry(title: '另一文档的标题', page: 2)];
    await tester.pumpWidget(_app(reopened));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('matia-outline-button')));
    await tester.pumpAndSettle();
    expect(find.text('重排后的标题'), findsNothing);
    expect(find.text('另一文档的标题'), findsOneWidget);
    await tester.tap(find.byKey(const Key('matia-outline-entry-0')));
    await tester.pumpAndSettle();
    expect(find.text('第 3 / 3 页'), findsOneWidget);
    expect(reopened.requested.last, 2);
  });

  testWidgets('目录空态：无 outline 时显示空提示', (tester) async {
    final doc = _FakeDocument(pageCount: 2);
    await tester.pumpWidget(_app(doc));
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const Key('matia-outline-button')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('matia-outline-empty')), findsOneWidget);

    await tester.tap(find.text('关闭'));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('matia-outline-empty')), findsNothing);
  });

  testWidgets('加载态：解码完成前显示进度', (tester) async {
    final doc = _FakeDocument(pageCount: 2);
    final completer = Completer<ui.Image>();
    await tester.pumpWidget(_app(doc, decoder: (frame) => completer.future));
    await tester.pump();
    expect(find.byKey(const Key('matia-reader-loading')), findsOneWidget);
    expect(find.byKey(const Key('matia-page-image')), findsNothing);

    completer.complete(_makeImage(4, 4));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('matia-reader-loading')), findsNothing);
    expect(find.byKey(const Key('matia-page-image')), findsOneWidget);
  });

  testWidgets('错误态与重试：解码失败后可恢复', (tester) async {
    final doc = _FakeDocument(pageCount: 2);
    var calls = 0;
    Future<ui.Image> flaky(MatiaPageFrame frame) async {
      calls++;
      if (calls == 1) {
        throw StateError('decode failed');
      }
      return _syncImage(frame);
    }

    await tester.pumpWidget(_app(doc, decoder: flaky));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('matia-reader-error')), findsOneWidget);
    expect(find.textContaining('加载失败'), findsOneWidget);
    expect(find.byKey(const Key('matia-page-image')), findsNothing);
    expect(find.byKey(const Key('matia-retry-button')), findsOneWidget);

    await tester.tap(find.byKey(const Key('matia-retry-button')));
    await tester.pumpAndSettle();
    expect(calls, 2);
    expect(find.byKey(const Key('matia-reader-error')), findsNothing);
    expect(find.byKey(const Key('matia-page-image')), findsOneWidget);
    expect(find.text('第 1 / 2 页'), findsOneWidget);
  });

  testWidgets('连续滚动模式：滚动更新页码并可切回翻页', (tester) async {
    final doc = _FakeDocument(pageCount: 3);
    await tester.pumpWidget(_app(doc));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('matia-continuous-list')), findsNothing);

    await tester.tap(find.byKey(const Key('matia-mode-continuous')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('matia-continuous-list')), findsOneWidget);
    expect(find.byKey(const Key('matia-continuous-page-0')), findsOneWidget);

    await tester.drag(
      find.byKey(const Key('matia-continuous-list')),
      const Offset(0, -2000),
    );
    await tester.pumpAndSettle();
    expect(find.text('第 3 / 3 页'), findsOneWidget);

    await tester.tap(find.byKey(const Key('matia-mode-paged')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('matia-continuous-list')), findsNothing);
    expect(find.byKey(const Key('matia-page-image')), findsOneWidget);
    expect(doc.requested.last, 2);
  });
}
