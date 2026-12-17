// MIG-2-b（H-14）：编辑工作区——中文 IME commit、工具栏命令、快捷键、状态显示。
//
// 壳层只做显示与输入转发；文本/光标/选区/页/缩放/撤销栈全在 presenter（H5）。
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'editor_session.dart';
import 'editor_state_view.dart';

/// 编辑工作区：输入区（提交即 `apply_txn` 文本插入）+ 工具栏 + 快捷键 + 状态栏。
class MatiaEditorWorkspace extends StatefulWidget {
  const MatiaEditorWorkspace({
    super.key,
    required this.session,
    this.title = '编辑',
    this.onDocumentChanged,
    this.draft,
    this.onBusyChanged,
    this.onDraftCommitted,
    this.locked = false,
  });

  final MatiaEditorSession session;
  final String title;
  final VoidCallback? onDocumentChanged;
  // 输入框随工作区销毁，尚未置入的文字随打开的文档保留。
  final TextEditingController? draft;
  final ValueChanged<bool>? onBusyChanged;
  final ValueChanged<String>? onDraftCommitted;
  final bool locked;

  @override
  State<MatiaEditorWorkspace> createState() => _MatiaEditorWorkspaceState();
}

class _MatiaEditorWorkspaceState extends State<MatiaEditorWorkspace> {
  final TextEditingController _localInput = TextEditingController();
  TextEditingController get _input => widget.draft ?? _localInput;
  final FocusNode _workspaceFocus = FocusNode();
  EditorStateView _state = EditorStateView.empty;
  String? _hint;
  bool _busy = false;

  bool get _composing {
    final value = _input.value;
    return value.isComposingRangeValid && !value.composing.isCollapsed;
  }

  bool get _canChangeParagraph =>
      !_busy && !widget.locked && _input.text.isEmpty && !_composing;

  @override
  void initState() {
    super.initState();
    _input.addListener(_draftChanged);
    _refresh();
  }

  @override
  void didUpdateWidget(covariant MatiaEditorWorkspace oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.draft != widget.draft) {
      (oldWidget.draft ?? _localInput).removeListener(_draftChanged);
      _input.addListener(_draftChanged);
    }
  }

  @override
  void dispose() {
    _input.removeListener(_draftChanged);
    _localInput.dispose();
    _workspaceFocus.dispose();
    super.dispose();
  }

  void _draftChanged() => setState(() {});

  Future<void> _refresh() async {
    try {
      final s = await widget.session.fetchState();
      if (!mounted) return;
      setState(() {
        _state = s;
        _hint = null;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() => _hint = '读取状态失败：$e');
    }
  }

  Future<void> _commitInput() async {
    if (_busy || widget.locked) return;
    final input = _input;
    final text = input.text;
    if (text.isEmpty) return;
    if (_composing) {
      setState(() => _hint = '请先在输入法中确认文字');
      return;
    }
    final parentBusy = widget.onBusyChanged;
    final changed = widget.onDocumentChanged;
    final committed = widget.onDraftCommitted;
    setState(() => _busy = true);
    parentBusy?.call(true);
    try {
      await widget.session.insertText(text);
      if (committed != null) {
        committed(text);
      } else if (mounted) {
        changed?.call();
        if (input.text == text) input.clear();
      }
      if (!mounted) return;
      await _refresh();
    } catch (e) {
      if (mounted) setState(() => _hint = '输入失败：$e');
    } finally {
      parentBusy?.call(false);
      if (mounted) setState(() => _busy = false);
    }
  }

  static bool _changesDocument(String commandId) =>
      commandId == EditorCommands.undo || commandId == EditorCommands.redo;

  bool _canRunCommand(String commandId) =>
      !_busy &&
      !widget.locked &&
      (!_changesDocument(commandId) || _canChangeParagraph);

  Future<void> _runCommand(String commandId) async {
    if (!_canRunCommand(commandId)) return;
    await _runAction(
      () => widget.session.invoke(commandId),
      rejected: '命令未接通：$commandId',
      failed: '命令失败',
      editsDocument: _changesDocument(commandId),
    );
  }

  Future<void> _selectParagraph(EditorParagraphView paragraph) async {
    if (!_canChangeParagraph ||
        _state.paragraphId == paragraph.id ||
        !_state.paragraphs.contains(paragraph)) {
      return;
    }
    await _runAction(
      () => widget.session.selectParagraph(paragraph),
      rejected: '无法选择段落',
      failed: '无法选择段落',
    );
  }

  Future<void> _runAction(
    Future<bool> Function() action, {
    required String rejected,
    required String failed,
    bool editsDocument = false,
  }) async {
    if (_busy || widget.locked) return;
    final parentBusy = widget.onBusyChanged;
    final changed = widget.onDocumentChanged;
    setState(() => _busy = true);
    parentBusy?.call(true);
    try {
      final ok = await action();
      if (ok && editsDocument) changed?.call();
      if (!mounted) return;
      await _refresh();
      if (!ok && mounted) {
        setState(() => _hint = rejected);
      }
    } catch (e) {
      if (mounted) setState(() => _hint = '$failed：$e');
    } finally {
      parentBusy?.call(false);
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return CallbackShortcuts(
      bindings: <ShortcutActivator, VoidCallback>{
        const SingleActivator(LogicalKeyboardKey.keyZ, control: true): () =>
            _runCommand(EditorCommands.undo),
        const SingleActivator(LogicalKeyboardKey.keyZ, meta: true): () =>
            _runCommand(EditorCommands.undo),
        const SingleActivator(
          LogicalKeyboardKey.keyZ,
          control: true,
          shift: true,
        ): () =>
            _runCommand(EditorCommands.redo),
        const SingleActivator(
          LogicalKeyboardKey.keyZ,
          meta: true,
          shift: true,
        ): () =>
            _runCommand(EditorCommands.redo),
        const SingleActivator(LogicalKeyboardKey.arrowLeft): () =>
            _runCommand(EditorCommands.cursorLeft),
        const SingleActivator(LogicalKeyboardKey.arrowRight): () =>
            _runCommand(EditorCommands.cursorRight),
        const SingleActivator(LogicalKeyboardKey.pageUp): () =>
            _runCommand(EditorCommands.pageUp),
        const SingleActivator(LogicalKeyboardKey.pageDown): () =>
            _runCommand(EditorCommands.pageDown),
      },
      child: Focus(
        focusNode: _workspaceFocus,
        autofocus: true,
        child: GestureDetector(
          behavior: HitTestBehavior.translucent,
          onTap: () => _workspaceFocus.requestFocus(),
          child: Container(
            color: const Color(0xFFF5F5F4),
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    Text(widget.title, style: theme.textTheme.titleMedium),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Text(
                        _statusLine(),
                        style: theme.textTheme.bodySmall,
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: <Widget>[
                    _toolButton('撤销 ^Z', EditorCommands.undo),
                    _toolButton('重做 ⇧^Z', EditorCommands.redo),
                    _toolButton('光标左 ←', EditorCommands.cursorLeft),
                    _toolButton('光标右 →', EditorCommands.cursorRight),
                    _toolButton('上一页 ⇞', EditorCommands.pageUp),
                    _toolButton('下一页 ⇟', EditorCommands.pageDown),
                    _toolButton('全选 ^A', EditorCommands.selectAll),
                    _toolButton('放大 +', EditorCommands.zoomIn),
                  ],
                ),
                const SizedBox(height: 12),
                Row(
                  children: <Widget>[
                    Expanded(
                      child: TextField(
                        key: const Key('editor-input'),
                        controller: _input,
                        enabled: !_busy && !widget.locked,
                        decoration: const InputDecoration(
                          labelText: '输入区（中文 IME commit 后提交）',
                          border: OutlineInputBorder(),
                          isDense: true,
                        ),
                        onSubmitted: (_) => _commitInput(),
                      ),
                    ),
                    const SizedBox(width: 8),
                    FilledButton(
                      key: const Key('editor-commit'),
                      onPressed: _busy || widget.locked ? null : _commitInput,
                      child: const Text('置入文档'),
                    ),
                  ],
                ),
                if (_hint != null) ...<Widget>[
                  const SizedBox(height: 6),
                  Text(
                    _hint!,
                    style: const TextStyle(color: Color(0xFFB3261E)),
                  ),
                ],
                const SizedBox(height: 12),
                Expanded(
                  child: Container(
                    key: const Key('editor-document'),
                    width: double.infinity,
                    padding: const EdgeInsets.all(20),
                    decoration: BoxDecoration(
                      color: Colors.white,
                      border: Border.all(color: const Color(0xFFD6D3D1)),
                      borderRadius: BorderRadius.circular(8),
                    ),
                    child: _paragraphs(theme),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _paragraphs(ThemeData theme) {
    final style = theme.textTheme.titleMedium?.copyWith(height: 1.6);
    if (_state.paragraphs.isEmpty) {
      return SingleChildScrollView(
        child: Text(_state.text.isEmpty ? '（空文档）' : _state.text, style: style),
      );
    }
    return ListView.builder(
      itemCount: _state.paragraphs.length,
      itemBuilder: (context, index) {
        final paragraph = _state.paragraphs[index];
        final active = paragraph.id == _state.paragraphId;
        final text = active ? _state.text : paragraph.preview;
        return ListTile(
          key: ValueKey('editor-paragraph-${paragraph.id}'),
          selected: active,
          enabled: active || _canChangeParagraph,
          onTap: !active && _canChangeParagraph
              ? () => _selectParagraph(paragraph)
              : null,
          title: Text(text.isEmpty ? '（空段落）' : text, style: style),
        );
      },
    );
  }

  String _statusLine() {
    final s = _state;
    final sel = s.hasSelection
        ? '选区 ${s.selectionStart}–${s.selectionEnd}'
        : '无选区';
    return '页 ${s.page + 1}/${s.pageCount} · 缩放 ${s.zoomPercent}% · 光标 ${s.cursor} · '
        '$sel · 撤销 ${s.undoDepth} · 重做 ${s.redoDepth}';
  }

  Widget _toolButton(String label, String commandId) {
    return OutlinedButton(
      key: Key('cmd-$commandId'),
      onPressed: _canRunCommand(commandId)
          ? () => _runCommand(commandId)
          : null,
      child: Text(label),
    );
  }
}
