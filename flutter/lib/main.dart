// MIG-1-a：Flutter 首屏闭环入口。
//
// 打开配置的 `.mta`（经 matia-abi v3 `MatiaAbiV3`），排版后显示页面。
// 所有文档/排版业务都在 Rust ABI 内（H5/H6）。
import 'dart:io';

import 'package:file_selector/file_selector.dart' as file_selector;
import 'package:flutter/material.dart';

import 'editor/editor_workspace.dart';
import 'ffi/native.dart';
import 'reader/page_view.dart';
import 'screens/workspace_shell.dart';

const String defaultDocumentPath = 'bench/a10-minimal/book.mta';
const String _compiledDocumentPath = String.fromEnvironment(
  'MATIA_DOCUMENT',
  defaultValue: defaultDocumentPath,
);

typedef DocumentOpener = Future<MatiaDocument> Function(String documentPath);

enum MatiaFileAction {
  open('打开', 'Matia', 'mta'),
  saveCopy('保存文档副本', 'Matia', 'mta'),
  exportPdf('导出 PDF', 'PDF', 'pdf'),
  exportMdeck('导出演示包', 'Matia 演示包', 'mdeck');

  const MatiaFileAction(this.label, this.fileType, this.extension);

  final String label;
  final String fileType;
  final String extension;
}

typedef DocumentPathPicker = Future<String?> Function(MatiaFileAction action);

Future<String?> pickDocumentPath(MatiaFileAction action) async {
  final types = [
    file_selector.XTypeGroup(
      label: action.fileType,
      extensions: [action.extension],
    ),
  ];
  if (action == MatiaFileAction.open) {
    return (await file_selector.openFile(acceptedTypeGroups: types))?.path;
  }
  return (await file_selector.getSaveLocation(
    acceptedTypeGroups: types,
    suggestedName: 'Matia.${action.extension}',
  ))?.path;
}

void main(List<String> arguments) {
  runApp(
    MatiaShellApp(documentPath: configuredDocumentPath(arguments: arguments)),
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
  final selected = File(documentPath);
  final absolute = selected.path == selected.absolute.path;
  for (final dir in candidates) {
    final doc = absolute ? selected : File('${dir.path}/$documentPath');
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
  final selected = File(documentPath);
  final docBytes =
      await (selected.path == selected.absolute.path
              ? selected
              : File('${root.path}/$documentPath'))
          .readAsBytes();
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
    this.pathPicker = pickDocumentPath,
  });

  final String documentPath;
  final DocumentOpener documentOpener;
  final DocumentPathPicker pathPicker;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Matia',
      theme: ThemeData(useMaterial3: true),
      home: MatiaHomePage(
        documentPath: documentPath,
        documentOpener: documentOpener,
        pathPicker: pathPicker,
      ),
    );
  }
}

class MatiaHomePage extends StatefulWidget {
  const MatiaHomePage({
    super.key,
    required this.documentPath,
    required this.documentOpener,
    required this.pathPicker,
  });

  final String documentPath;
  final DocumentOpener documentOpener;
  final DocumentPathPicker pathPicker;

  @override
  State<MatiaHomePage> createState() => _MatiaHomePageState();
}

class _MatiaHomePageState extends State<MatiaHomePage> {
  MatiaDocument? _document;
  Object? _error;
  bool _opening = true;
  bool _editing = false;
  bool _layoutDirty = false;
  bool _fileAction = false;
  int _editRevision = 0;
  int _savedRevision = 0;
  String? _publishMessage;
  bool _publishError = false;
  late String _documentPath = widget.documentPath;

  @override
  void initState() {
    super.initState();
    _open(initial: true);
  }

  Future<void> _open({bool initial = false, String? path}) async {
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
      final target = path ?? _documentPath;
      final document = await widget.documentOpener(target);
      if (!mounted) {
        document.dispose();
        return;
      }
      final previous = _document;
      setState(() {
        _document = document;
        _documentPath = target;
        _opening = false;
        _editing = false;
        _layoutDirty = false;
        _editRevision = 0;
        _savedRevision = 0;
        _publishMessage = null;
      });
      previous?.dispose();
    } catch (e) {
      if (!mounted) {
        return;
      }
      setState(() {
        if (_document == null) _error = e;
        _opening = false;
      });
      if (_document != null) {
        _showError('打开失败', e);
      }
    }
  }

  void _showError(String action, Object error) {
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(SnackBar(content: Text('$action：${_errorDetail(error)}')));
  }

  String _errorDetail(Object error) {
    if (error is MatiaAbiException) {
      return error.code == 0
          ? error.message
          : '${error.message}（MT-${error.code.abs()}）';
    }
    if (error is FileSystemException) {
      return error.osError?.message ?? error.message;
    }
    return '$error';
  }

  Future<bool> _confirm(String title, String detail) async {
    return await showDialog<bool>(
          context: context,
          builder: (dialogContext) => AlertDialog(
            title: Text(title),
            content: Text(detail),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(dialogContext, false),
                child: const Text('取消'),
              ),
              FilledButton(
                onPressed: () => Navigator.pop(dialogContext, true),
                child: const Text('继续'),
              ),
            ],
          ),
        ) ??
        false;
  }

  Future<void> _openCopy() async {
    if (_fileAction) return;
    setState(() => _fileAction = true);
    try {
      final path = await widget.pathPicker(MatiaFileAction.open);
      if (!mounted || path == null) return;
      if (_editRevision != _savedRevision &&
          !await _confirm('打开其他文档', '当前文档有未保存的改动。继续打开？')) {
        return;
      }
      if (mounted) await _open(path: File(path).absolute.path);
    } catch (error) {
      if (mounted) _showError('打开失败', error);
    } finally {
      if (mounted) setState(() => _fileAction = false);
    }
  }

  Future<void> _publish(
    MatiaDesktopDocument document,
    MatiaFileAction action,
  ) async {
    if (_fileAction) return;
    final label = action.label;
    final extension = '.${action.extension}';
    setState(() => _fileAction = true);
    try {
      final picked = await widget.pathPicker(action);
      if (!mounted || picked == null) return;
      // The dialog confirms replacement for the exact path it returns.
      // Some platform implementations leave the extension off.
      var path = File(picked).absolute.path;
      if (!path.toLowerCase().endsWith(extension)) {
        path += extension;
        final exists = await FileSystemEntity.type(path, followLinks: false);
        if (!mounted) return;
        if (exists != FileSystemEntityType.notFound &&
            !await _confirm('替换已有文件', path)) {
          return;
        }
      }
      if (!mounted) return;
      final revision = _editRevision;
      setState(() {
        _publishMessage = '$label中…';
        _publishError = false;
      });
      await switch (action) {
        MatiaFileAction.saveCopy => document.saveCopy(path),
        MatiaFileAction.exportPdf => document.exportPdf(path),
        MatiaFileAction.exportMdeck => document.exportMdeck(path),
        MatiaFileAction.open => throw ArgumentError.value(action),
      };
      if (!mounted) return;
      setState(() {
        if (action == MatiaFileAction.saveCopy) _savedRevision = revision;
        _publishMessage = '$label成功\n$path';
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _publishMessage = '$label失败：${_errorDetail(error)}';
        _publishError = true;
      });
    } finally {
      if (mounted) setState(() => _fileAction = false);
    }
  }

  Widget _buildPublish(MatiaDesktopDocument document) {
    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        Align(
          alignment: Alignment.centerLeft,
          child: Wrap(
            spacing: 12,
            children: [
              FilledButton(
                onPressed: _fileAction
                    ? null
                    : () => _publish(document, MatiaFileAction.exportPdf),
                child: const Text('导出 PDF'),
              ),
              FilledButton.tonal(
                onPressed: _fileAction
                    ? null
                    : () => _publish(document, MatiaFileAction.exportMdeck),
                child: const Text('导出演示包'),
              ),
              OutlinedButton(
                onPressed: _fileAction
                    ? null
                    : () => _publish(document, MatiaFileAction.saveCopy),
                child: const Text('保存文档副本'),
              ),
            ],
          ),
        ),
        if (_publishMessage case final message?)
          Padding(
            padding: const EdgeInsets.only(top: 12),
            child: Semantics(
              liveRegion: true,
              child: SelectableText(
                message,
                style: _publishError
                    ? TextStyle(color: Theme.of(context).colorScheme.error)
                    : null,
              ),
            ),
          ),
        const Padding(
          padding: EdgeInsets.only(top: 12),
          child: Text('演示包（.mdeck）可用 ZIP 工具解压，在浏览器中打开 player.html 离线播放。'),
        ),
      ],
    );
  }

  Widget _buildWriting(MatiaDesktopDocument document) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Align(
          alignment: Alignment.centerLeft,
          child: TextButton(
            onPressed: () {
              try {
                if (_editing && _layoutDirty) document.refreshLayout();
                setState(() {
                  _editing = !_editing;
                  _layoutDirty = false;
                });
              } catch (error) {
                _showError('更新排版失败', error);
              }
            },
            child: Text(_editing ? '查看排版' : '编辑正文段落'),
          ),
        ),
        Expanded(
          child: _editing
              ? MatiaEditorWorkspace(
                  session: document.editor,
                  title: '正文段落',
                  onDocumentChanged: () {
                    _editRevision++;
                    _layoutDirty = true;
                  },
                )
              : MatiaReader(document: document),
        ),
      ],
    );
  }

  @override
  void dispose() {
    _document?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final document = _document;
    final desktop = document is MatiaDesktopDocument ? document : null;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Matia'),
        actions: [
          if (desktop != null)
            TextButton(
              onPressed: _fileAction || _opening ? null : _openCopy,
              child: const Text('打开 .mta'),
            ),
        ],
      ),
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
              editorBuilder: (BuildContext context) => desktop == null
                  ? MatiaReader(document: document!)
                  : _buildWriting(desktop),
              publishBuilder: desktop == null
                  ? null
                  : (_) => _buildPublish(desktop),
            ),
    );
  }
}
