import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:matia/ffi/native.dart';
import 'package:matia/main.dart' as app;
import 'package:matia/reader/page_view.dart';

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
