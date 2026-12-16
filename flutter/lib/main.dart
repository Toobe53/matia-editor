// MIG-1-a：Flutter 首屏闭环入口。
//
// 打开配置的 `.mta`（经 matia-abi v3 `MatiaAbiV3`），排版后显示页面。
// 所有文档/排版业务都在 Rust ABI 内（H5/H6）。
import 'dart:io';

import 'package:flutter/material.dart';

import 'ffi/native.dart';
import 'reader/page_view.dart';
import 'screens/workspace_shell.dart';

const String defaultDocumentPath = 'bench/a10-minimal/book.mta';
const String _compiledDocumentPath = String.fromEnvironment(
  'MATIA_DOCUMENT',
  defaultValue: defaultDocumentPath,
);

typedef DocumentOpener = Future<MatiaDocument> Function(String documentPath);

void main(List<String> arguments) {
  runApp(
    MatiaShellApp(
      documentPath: configuredDocumentPath(arguments: arguments),
    ),
  );
}

/// 选择启动文档。命令行优先，其次运行期环境变量、编译期 dart-define。
String configuredDocumentPath({
  List<String> arguments = const <String>[],
  Map<String, String>? environment,
  String compiledPath = _compiledDocumentPath,
}) {
  for (final argument in arguments) {
    const prefix = '--document=';
    if (argument.startsWith(prefix) && argument.length > prefix.length) {
      return argument.substring(prefix.length);
    }
  }
  final runtimePath = (environment ?? Platform.environment)['MATIA_DOCUMENT'];
  if (runtimePath != null && runtimePath.isNotEmpty) {
    return runtimePath;
  }
  return compiledPath.isEmpty ? defaultDocumentPath : compiledPath;
}

/// 从当前目录或可执行文件（.app）向上找仓库根（含所选文档和字体）。
Directory findRepoRoot(String documentPath) {
  final candidates = <Directory>[
    Directory.current,
    ..._ancestors(File(Platform.resolvedExecutable).parent),
  ];
  for (final dir in candidates) {
    final doc = File('${dir.path}/$documentPath');
    final font = File('${dir.path}/assets/fonts/SourceHanSansSC-Regular.otf');
    if (doc.existsSync() && font.existsSync()) {
      return dir;
    }
  }
  throw StateError(
    '找不到仓库根（$documentPath + assets/fonts/），'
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

/// 打开所选文档（真实 FFI 调用，壳层不碰排版）。
Future<MatiaDocument> openDocument(String documentPath) async {
  final root = findRepoRoot(documentPath);
  final docBytes = await File('${root.path}/$documentPath').readAsBytes();
  final fontBytes = await File(
    '${root.path}/assets/fonts/SourceHanSansSC-Regular.otf',
  ).readAsBytes();
  return MatiaNativeDocument.open(document: docBytes, font: fontBytes);
}

class MatiaShellApp extends StatelessWidget {
  const MatiaShellApp({
    super.key,
    this.documentPath = defaultDocumentPath,
    this.documentOpener = openDocument,
  });

  final String documentPath;
  final DocumentOpener documentOpener;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Matia',
      theme: ThemeData(useMaterial3: true),
      home: MatiaHomePage(
        documentPath: documentPath,
        documentOpener: documentOpener,
      ),
    );
  }
}

class MatiaHomePage extends StatefulWidget {
  const MatiaHomePage({
    super.key,
    required this.documentPath,
    required this.documentOpener,
  });

  final String documentPath;
  final DocumentOpener documentOpener;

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
      final document = await widget.documentOpener(widget.documentPath);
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
