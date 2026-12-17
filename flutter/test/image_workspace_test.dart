import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:matia/ffi/native.dart';
import 'package:matia/main.dart';

void main() {
  final dylib = Platform.environment['MATIA_ABI_DYLIB'];

  testWidgets('图像工作区经真实 ABI 列出并预览 demo PNG', (tester) async {
    const path = '../bench/beta-demo/demo.mta';
    final font = File('../assets/fonts/SourceHanSerifSC-Regular.otf');
    final native = MatiaNativeDocument.open(
      document: File(path).readAsBytesSync(),
      font: font.readAsBytesSync(),
      dylibPath: dylib,
    );
    await tester.pumpWidget(
      MatiaShellApp(documentPath: path, documentOpener: (_) async => native),
    );
    await tester.pump();
    await tester.pump();
    await tester.tap(find.byKey(const Key('matia-ws-image')));
    await tester.pump();

    const name = 'figs/demo-figure.png';
    expect(find.text(name), findsOneWidget);
    expect(find.text('选择一项素材查看预览'), findsOneWidget);
    await tester.tap(find.text(name));
    await tester.pump();

    final image = tester.widget<Image>(find.byType(Image));
    expect(image.semanticLabel, '$name 的预览');
    expect(image.image, isA<MemoryImage>());
    expect((image.image as MemoryImage).bytes.take(8), [
      137,
      80,
      78,
      71,
      13,
      10,
      26,
      10,
    ]);
  }, skip: dylib == null);
}
