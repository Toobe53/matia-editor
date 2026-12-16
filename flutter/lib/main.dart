// MIG-1-a：Flutter 首屏闭环入口。
//
// 打开 `bench/a10-minimal/book.mta`（经 matia-abi v3 `MatiaAbiV3`），排版后
// 显示第一页并支持翻页。所有文档/排版业务都在 Rust ABI 内（H5/H6）。
import 'dart:io';

import 'package:flutter/material.dart';

import 'ffi/native.dart';
import 'reader/page_view.dart';
import 'screens/workspace_shell.dart';

void main() {
  runApp(const MatiaShellApp());
}

/// 从当前目录或可执行文件（.app）向上找仓库根（含 A-10 样张和字体）。
Directory findRepoRoot() {
  final candidates = <Directory>[
    Directory.current,
    ..._ancestors(File(Platform.resolvedExecutable).parent),
  ];
  for (final dir in candidates) {
    final doc = File('${dir.path}/bench/a10-minimal/book.mta');
    final font = File('${dir.path}/assets/fonts/SourceHanSansSC-Regular.otf');
    if (doc.existsSync() && font.existsSync()) {
      return dir;
    }
  }
  throw StateError(
    '找不到仓库根（bench/a10-minimal/book.mta + assets/fonts/），'
    '当前目录: ${Directory.current.path}',
  );
}

List<Directory> _ancestors(Directory start) {
  final out = <Directory>[];
  var dir = start;
  for (var i = 0; i < 12; i++) {
    out.add(dir);
    final parent = dir.parent;
    if (parent.path == dir.path) {
      break;
    }
    dir = parent;
  }
  return out;
}

/// 打开默认样张（真实 FFI 调用，壳层不碰排版）。
Future<MatiaDocument> openDefaultDocument() async {
  final root = findRepoRoot();
  final docBytes =
      await File('${root.path}/bench/a10-minimal/book.mta').readAsBytes();
  final fontBytes = await File(
    '${root.path}/assets/fonts/SourceHanSansSC-Regular.otf',
  ).readAsBytes();
  return MatiaNativeDocument.open(document: docBytes, font: fontBytes);
}

class MatiaShellApp extends StatelessWidget {
  const MatiaShellApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Matia',
      theme: ThemeData(useMaterial3: true),
      home: const MatiaHomePage(),
    );
  }
}

class MatiaHomePage extends StatefulWidget {
  const MatiaHomePage({super.key});

  @override
  State<MatiaHomePage> createState() => _MatiaHomePageState();
}

class _MatiaHomePageState extends State<MatiaHomePage> {
  MatiaDocument? _document;
  Object? _error;
  bool _opening = true;

  @override
  void initState() {
    super.initState();
    _open(initial: true);
  }

  Future<void> _open({bool initial = false}) async {
    if (initial) {
      _opening = true;
      _error = null;
    } else {
      setState(() {
        _opening = true;
        _error = null;
      });
    }
    try {
      final document = await openDefaultDocument();
      if (!mounted) {
        document.dispose();
        return;
      }
      setState(() {
        _document = document;
        _opening = false;
      });
    } catch (e) {
      if (!mounted) {
        return;
      }
      setState(() {
        _error = e;
        _opening = false;
      });
    }
  }

  @override
  void dispose() {
    _document?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final document = _document;
    return Scaffold(
      appBar: AppBar(title: const Text('Matia')),
      body: _opening
          ? const Center(child: CircularProgressIndicator())
          : _error != null
              ? Center(
                  child: Padding(
                    padding: const EdgeInsets.all(24),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text('打开失败：$_error', textAlign: TextAlign.center),
                        const SizedBox(height: 12),
                        FilledButton(
                          onPressed: () => _open(),
                          child: const Text('重试'),
                        ),
                      ],
                    ),
                  ),
                )
              : MatiaWorkspaceShell(
                  editorBuilder: (BuildContext context) =>
                      MatiaReader(document: document!),
                ),
    );
  }
}
