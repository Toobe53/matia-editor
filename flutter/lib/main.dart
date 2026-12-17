// MIG-1-a：Flutter 首屏闭环入口。
//
// 打开配置的 `.mta`（经 matia-abi v3 `MatiaAbiV3`），排版后显示页面。
// 所有文档/排版业务都在 Rust ABI 内（H5/H6）。
import 'dart:io';
import 'dart:ui' show AppExitResponse;

import 'package:file_selector/file_selector.dart' as file_selector;
import 'package:flutter/material.dart';

import 'editor/editor_workspace.dart';
import 'ffi/native.dart';
import 'reader/page_view.dart';
import 'screens/image_workspace.dart';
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
  final _draft = TextEditingController();
  late final AppLifecycleListener _lifecycle;
  bool _editBusy = false;
  bool _exitPrompt = false;
  bool get _busy => _fileAction || _pluginBusy || _editBusy || _opening;
  bool get _unsaved =>
      _draft.text.isNotEmpty || _editRevision != _savedRevision;

  MatiaDocument? _document;
  Object? _error;
  bool _opening = true;
  bool _editing = false;
  bool _layoutDirty = false;
  bool _fileAction = false;
  bool _pluginBusy = false;
  bool _pluginEnabled = false;
  bool _pluginCanUndo = false;
  int _editRevision = 0;
  int _savedRevision = 0;
  int _layoutRevision = 0;
  int _externalEditRevision = 0;
  String? _pluginMessage;
  bool _pluginError = false;
  String? _publishMessage;
  bool _publishError = false;
  late String _documentPath = widget.documentPath;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(onExitRequested: _requestExit);
    _open(initial: true);
  }

  Future<AppExitResponse> _requestExit() async {
    if (_busy || _exitPrompt) return AppExitResponse.cancel;
    if (!_unsaved) return AppExitResponse.exit;
    _exitPrompt = true;
    try {
      final choice = await showDialog<String>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: const Text('退出 Matia？'),
          content: const Text('当前文档有未保存的改动或尚未置入的文字。'),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(ctx),
              child: const Text('取消'),
            ),
            TextButton(
              onPressed: () => Navigator.pop(ctx, 'discard'),
              child: const Text('放弃并退出'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(ctx, 'save'),
              child: const Text('保存副本后退出'),
            ),
          ],
        ),
      );
      if (!mounted || _busy) return AppExitResponse.cancel;
      if (choice == 'discard') return AppExitResponse.exit;
      final document = _document;
      if (choice == 'save' && document is MatiaDesktopDocument) {
        await _publish(document, MatiaFileAction.saveCopy);
        if (mounted && !_unsaved) return AppExitResponse.exit;
      }
      return AppExitResponse.cancel;
    } finally {
      _exitPrompt = false;
    }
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
      // 只有新文档已成功打开，才释放旧文档的草稿。
      _draft.clear();
      setState(() {
        _document = document;
        _documentPath = target;
        _opening = false;
        _editing = false;
        _layoutDirty = false;
        _editRevision = 0;
        _savedRevision = 0;
        _layoutRevision = 0;
        _pluginEnabled = false;
        _pluginCanUndo = false;
        _pluginMessage = null;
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
    if (_busy || _exitPrompt) return;
    setState(() => _fileAction = true);
    try {
      final path = await widget.pathPicker(MatiaFileAction.open);
      if (!mounted || path == null) return;
      if (_unsaved && !await _confirm('打开其他文档', '继续打开将放弃未保存的改动和输入框里尚未置入的文字。')) {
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
    if (_busy) return;
    final label = action.label;
    final extension = '.${action.extension}';
    setState(() => _fileAction = true);
    try {
      if (_draft.text.isNotEmpty) {
        final value = _draft.value;
        if (value.isComposingRangeValid && !value.composing.isCollapsed) {
          _showError(label, '请回到编辑区，在输入法中确认文字后重试');
          return;
        }
        if (!await _confirm('输入框里还有文字', '继续会先把草稿置入正文，再$label。取消会保留草稿。') ||
            !mounted) {
          return;
        }
        if (_draft.text != value.text) return;
        await document.editor.insertText(value.text);
        if (!mounted) return;
        // A canceled picker or a failed write leaves the committed text in
        // the open document. Reload the editor even if no file was written.
        setState(() {
          _editRevision++;
          _externalEditRevision++;
          _layoutDirty = true;
        });
        if (_draft.text != value.text) return;
        _draft.clear();
      }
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
      final detail =
          action == MatiaFileAction.saveCopy &&
              error is MatiaAbiException &&
              error.code == 1002
          ? '无法完整保留文档格式，已停止写入。请保留原件并复制需要的文字（MT-1002）'
          : _errorDetail(error);
      setState(() {
        _publishMessage = '$label失败：$detail';
        _publishError = true;
      });
      if (_exitPrompt) _showError('$label失败', detail);
    } finally {
      if (mounted) setState(() => _fileAction = false);
    }
  }

  Future<void> _toggleHeadingPlugin(MatiaHeadingPluginDocument document) async {
    if (_busy || _exitPrompt) return;
    final enabled = !_pluginEnabled;
    setState(() => _pluginBusy = true);
    try {
      if (enabled &&
          !await _confirm(
            '启用标题示例插件',
            '允许内置 Python 插件读取当前文档并修改首个标题？授权仅用于本次打开。',
          )) {
        return;
      }
      if (!mounted) return;
      document.setHeadingPluginEnabled(enabled);
      setState(() {
        _pluginEnabled = enabled;
        _pluginMessage = enabled ? '标题插件已启用' : '标题插件已停用';
        _pluginError = false;
      });
    } catch (error) {
      if (mounted) _setPluginError(error);
    } finally {
      if (mounted) setState(() => _pluginBusy = false);
    }
  }

  Future<void> _runHeadingPlugin(
    MatiaHeadingPluginDocument document, {
    bool undo = false,
  }) async {
    if (_busy || _exitPrompt) return;
    setState(() {
      _pluginBusy = true;
      _pluginMessage = undo ? '正在撤销标题修改…' : '正在运行标题插件…';
      _pluginError = false;
    });
    try {
      final changed = await document.runHeadingPlugin(undo: undo);
      if (!mounted) return;
      if (changed) {
        setState(() {
          _pluginCanUndo = !undo;
          _editRevision++;
          _layoutDirty = true;
        });
      }
      if (_layoutDirty) {
        document.refreshLayout();
        setState(() {
          _layoutDirty = false;
          _layoutRevision++;
        });
      }
      setState(() {
        _pluginMessage = changed ? (undo ? '已撤销标题修改' : '已给首个标题添加前缀') : '标题未改动';
      });
    } catch (error) {
      if (mounted) _setPluginError(error);
    } finally {
      if (mounted) setState(() => _pluginBusy = false);
    }
  }

  void _setPluginError(Object error) => setState(() {
    _pluginMessage = _errorDetail(error);
    _pluginError = true;
  });

  Widget _buildPluginControls(MatiaHeadingPluginDocument document) {
    final busy = _busy;
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 8, 12, 4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Wrap(
            spacing: 8,
            children: [
              OutlinedButton(
                onPressed: busy ? null : () => _toggleHeadingPlugin(document),
                child: Text(_pluginEnabled ? '停用标题插件' : '启用标题插件'),
              ),
              FilledButton.tonal(
                onPressed: busy || !_pluginEnabled
                    ? null
                    : () => _runHeadingPlugin(document),
                child: const Text('添加标题前缀'),
              ),
              OutlinedButton(
                onPressed: busy || !_pluginEnabled || !_pluginCanUndo
                    ? null
                    : () => _runHeadingPlugin(document, undo: true),
                child: const Text('撤销标题修改'),
              ),
            ],
          ),
          if (_pluginMessage case final message?)
            Semantics(
              liveRegion: true,
              child: Text(
                message,
                style: _pluginError
                    ? TextStyle(color: Theme.of(context).colorScheme.error)
                    : null,
              ),
            ),
        ],
      ),
    );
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
                onPressed: _busy
                    ? null
                    : () => _publish(document, MatiaFileAction.exportPdf),
                child: const Text('导出 PDF'),
              ),
              FilledButton.tonal(
                onPressed: _busy
                    ? null
                    : () => _publish(document, MatiaFileAction.exportMdeck),
                child: const Text('导出演示包'),
              ),
              OutlinedButton(
                onPressed: _busy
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
            onPressed: _busy
                ? null
                : () {
                    try {
                      if (_layoutDirty) document.refreshLayout();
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
                  key: ValueKey(_externalEditRevision),
                  session: document.editor,
                  draft: _draft,
                  onDraftCommitted: (text) {
                    if (!mounted || !identical(_document, document)) return;
                    _editRevision++;
                    _layoutDirty = true;
                    if (_draft.text == text) _draft.clear();
                  },
                  locked: _busy,
                  onBusyChanged: (busy) {
                    if (mounted) setState(() => _editBusy = busy);
                  },
                  title: '正文段落',
                  onDocumentChanged: () {
                    if (!mounted) return;
                    _editRevision++;
                    _layoutDirty = true;
                  },
                )
              : MatiaReader(key: ValueKey(_layoutRevision), document: document),
        ),
      ],
    );
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    _draft.dispose();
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
              onPressed: _busy ? null : _openCopy,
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
              imageBuilder: document is MatiaImageDocument
                  ? (_) => MatiaImageWorkspace(document: document)
                  : null,
              publishBuilder: desktop == null
                  ? null
                  : (_) => _buildPublish(desktop),
              pluginControlsBuilder: document is MatiaHeadingPluginDocument
                  ? (_) => _buildPluginControls(document)
                  : null,
            ),
    );
  }
}
