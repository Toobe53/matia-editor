import 'package:flutter/material.dart';

void main() {
  runApp(const MatiaShellApp());
}

/// MIG-0-b 最小壳入口：只占位，不含任何文档/排版业务。
class MatiaShellApp extends StatelessWidget {
  const MatiaShellApp({super.key});

  @override
  Widget build(BuildContext context) {
    return const MaterialApp(
      title: 'Matia',
      home: Scaffold(body: Center(child: Text('Matia shell skeleton'))),
    );
  }
}
