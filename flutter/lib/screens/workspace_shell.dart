// H-10 / MIG-2-a：Flutter 七工作区壳 + 命令面板 + 插件工作区描述符渲染。
//
// 边界（H5/H6/H7）：
// - 壳层只做导航/只读展示，不写文档/排版/撤销/权限判定业务；
// - 写作工作区通过 [editorBuilder] 复用已有 reader（真实 FFI 文档）；
// - 命令面板数据来自 presenter registry 的只读 JSON 资产（230 条）；
// - 插件工作区只按 `matia.workspace/1` 白名单面板渲染，不执行描述符代码/URL。
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../descriptor/plugin_workspace_view.dart';
import '../descriptor/workspace_descriptor.dart';
import '../palette/command_palette.dart';
import '../palette/command_registry.dart';
import 'workspace_area.dart';
import 'workspace_theme.dart';
import 'workspace_views.dart';

/// 插件工作区描述符资产（fixture；后续由 ABI `matia_plugin_workspace_descriptor` 提供）。
const String kPluginWorkspaceAsset = 'assets/workspaces/quizbank.json';

class MatiaWorkspaceShell extends StatefulWidget {
  const MatiaWorkspaceShell({
    super.key,
    required this.editorBuilder,
    this.imageBuilder,
    this.publishBuilder,
    this.pluginControlsBuilder,
    this.commandRegistry,
    this.pluginWorkspace,
  });

  /// 写作工作区的画布（真实应用传入 `MatiaReader(document: …)`；测试注入占位）。
  final WidgetBuilder editorBuilder;
  final WidgetBuilder? imageBuilder;
  final WidgetBuilder? publishBuilder;
  final WidgetBuilder? pluginControlsBuilder;

  /// 测试可注入的 registry；为空时从资产加载。
  final CommandRegistry? commandRegistry;

  /// 测试可注入的描述符解析结果；为空时从资产加载。
  final WorkspaceParseResult? pluginWorkspace;

  @override
  State<MatiaWorkspaceShell> createState() => _MatiaWorkspaceShellState();
}

class _MatiaWorkspaceShellState extends State<MatiaWorkspaceShell> {
  MatiaWorkspaceArea _area = MatiaWorkspaceArea.editor;
  bool _paletteOpen = false;
  CommandRegistry? _commands;
  WorkspaceParseResult? _pluginWorkspace;
  String? _commandLoadError;

  @override
  void initState() {
    super.initState();
    _commands = widget.commandRegistry;
    _pluginWorkspace = widget.pluginWorkspace;
    if (_commands == null) {
      _loadCommands();
    }
    if (_pluginWorkspace == null) {
      _loadPluginWorkspace();
    }
  }

  Future<void> _loadCommands() async {
    try {
      final CommandRegistry registry = await CommandRegistry.load();
      if (!mounted) {
        return;
      }
      setState(() => _commands = registry);
    } catch (e) {
      if (!mounted) {
        return;
      }
      setState(() => _commandLoadError = '$e');
    }
  }

  Future<void> _loadPluginWorkspace() async {
    try {
      final String text = await rootBundle.loadString(kPluginWorkspaceAsset);
      if (!mounted) {
        return;
      }
      setState(() => _pluginWorkspace = parseWorkspaceDescriptor(text));
    } catch (_) {
      if (!mounted) {
        return;
      }
      setState(
        () => _pluginWorkspace = WorkspaceParseResult.failure(
          const WorkspaceDescriptorError(
            kWorkspaceInvalidCode,
            '无法读取插件工作区描述符资产',
          ),
        ),
      );
    }
  }

  void _togglePalette() {
    setState(() => _paletteOpen = !_paletteOpen);
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      key: const Key('matia-shell'),
      backgroundColor: kMatiaCanvas,
      body: CallbackShortcuts(
        bindings: <ShortcutActivator, VoidCallback>{
          const SingleActivator(LogicalKeyboardKey.keyK, meta: true):
              _togglePalette,
          const SingleActivator(LogicalKeyboardKey.keyK, control: true):
              _togglePalette,
          const SingleActivator(LogicalKeyboardKey.escape): () {
            if (_paletteOpen) {
              setState(() => _paletteOpen = false);
            }
          },
        },
        child: Focus(
          autofocus: true,
          child: Stack(
            children: <Widget>[
              Column(
                children: <Widget>[
                  _WorkspaceTopBar(
                    area: _area,
                    onSelect: (MatiaWorkspaceArea area) {
                      setState(() {
                        _area = area;
                        _paletteOpen = false;
                      });
                    },
                    onOpenPalette: _togglePalette,
                  ),
                  Expanded(
                    child: KeyedSubtree(
                      key: Key('matia-ws-body-${_area.name}'),
                      child: _buildBody(),
                    ),
                  ),
                  _StatusBar(area: _area, commandCount: _commands?.count),
                ],
              ),
              if (_paletteOpen)
                Positioned.fill(
                  child: GestureDetector(
                    onTap: () => setState(() => _paletteOpen = false),
                    child: Container(
                      color: const Color(0x33000000),
                      alignment: Alignment.topCenter,
                      padding: const EdgeInsets.only(top: 64),
                      child: GestureDetector(
                        onTap: () {},
                        child: _buildPalette(),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildPalette() {
    final CommandRegistry? commands = _commands;
    if (commands != null) {
      return CommandPalette(
        registry: commands,
        onClose: () => setState(() => _paletteOpen = false),
      );
    }
    return Container(
      key: const Key('matia-palette-placeholder'),
      width: 420,
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: kMatiaSurface,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: kMatiaLine),
      ),
      child: Text(
        _commandLoadError == null
            ? '命令注册表加载中…'
            : '命令注册表加载失败：$_commandLoadError',
        style: const TextStyle(fontSize: 12, color: kMatiaMuted),
      ),
    );
  }

  Widget _buildBody() {
    switch (_area) {
      case MatiaWorkspaceArea.editor:
        return widget.editorBuilder(context);
      case MatiaWorkspaceArea.plugin:
        final WorkspaceParseResult? result = _pluginWorkspace;
        final workspace = result == null
            ? const PluginAssetPlaceholder(message: '插件工作区描述符加载中…')
            : PluginWorkspaceView(result: result);
        final controls = widget.pluginControlsBuilder?.call(context);
        return controls == null
            ? workspace
            : Column(
                children: [
                  controls,
                  Expanded(child: workspace),
                ],
              );
      case MatiaWorkspaceArea.image:
        return widget.imageBuilder?.call(context) ??
            const Center(child: Text('当前文档无法读取图像素材'));
      case MatiaWorkspaceArea.motion:
      case MatiaWorkspaceArea.interactive:
      case MatiaWorkspaceArea.settings:
        return FixtureWorkspaceView(area: _area);
      case MatiaWorkspaceArea.publish:
        return widget.publishBuilder?.call(context) ??
            FixtureWorkspaceView(area: _area);
    }
  }
}

class _WorkspaceTopBar extends StatelessWidget {
  const _WorkspaceTopBar({
    required this.area,
    required this.onSelect,
    required this.onOpenPalette,
  });

  final MatiaWorkspaceArea area;
  final ValueChanged<MatiaWorkspaceArea> onSelect;
  final VoidCallback onOpenPalette;

  @override
  Widget build(BuildContext context) {
    return Container(
      height: 48,
      decoration: const BoxDecoration(
        color: kMatiaSide,
        border: Border(bottom: BorderSide(color: kMatiaLine)),
      ),
      padding: const EdgeInsets.symmetric(horizontal: 10),
      child: Row(
        children: <Widget>[
          const Text(
            'Matia',
            style: TextStyle(
              fontSize: 15,
              fontWeight: FontWeight.w700,
              color: kMatiaInk,
            ),
          ),
          const SizedBox(width: 8),
          Expanded(
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                children: <Widget>[
                  for (final MatiaWorkspaceArea item
                      in MatiaWorkspaceArea.values)
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 2),
                      child: InkWell(
                        key: Key(item.keyName),
                        borderRadius: BorderRadius.circular(6),
                        onTap: () => onSelect(item),
                        child: Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 10,
                            vertical: 6,
                          ),
                          decoration: BoxDecoration(
                            color: item == area
                                ? kMatiaAccentSoft
                                : Colors.transparent,
                            borderRadius: BorderRadius.circular(6),
                          ),
                          child: Text(
                            item.label,
                            style: TextStyle(
                              fontSize: 12,
                              color: item == area ? kMatiaAccent : kMatiaMuted,
                              fontWeight: item == area
                                  ? FontWeight.w600
                                  : FontWeight.w400,
                            ),
                          ),
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
          const SizedBox(width: 8),
          InkWell(
            key: const Key('matia-open-palette'),
            borderRadius: BorderRadius.circular(6),
            onTap: onOpenPalette,
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
              decoration: BoxDecoration(
                color: kMatiaSurface,
                border: Border.all(color: kMatiaLine2),
                borderRadius: BorderRadius.circular(6),
              ),
              child: const Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Icon(Icons.search, size: 15, color: kMatiaMuted),
                  SizedBox(width: 4),
                  Text(
                    '⌘K 命令面板',
                    style: TextStyle(fontSize: 12, color: kMatiaMuted),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _StatusBar extends StatelessWidget {
  const _StatusBar({required this.area, required this.commandCount});

  final MatiaWorkspaceArea area;
  final int? commandCount;

  @override
  Widget build(BuildContext context) {
    return Container(
      height: 26,
      decoration: const BoxDecoration(
        color: kMatiaSide,
        border: Border(top: BorderSide(color: kMatiaLine)),
      ),
      padding: const EdgeInsets.symmetric(horizontal: 12),
      child: Row(
        children: <Widget>[
          const Icon(Icons.circle, size: 8, color: kMatiaOk),
          const SizedBox(width: 6),
          Text(
            '本地工作区 · ${area.label}',
            style: const TextStyle(fontSize: 11, color: kMatiaMuted),
          ),
          const Spacer(),
          Text(
            commandCount == null ? '命令注册表加载中' : '命令 $commandCount 条（只读）',
            key: const Key('matia-status-command-count'),
            style: const TextStyle(fontSize: 11, color: kMatiaFaint),
          ),
        ],
      ),
    );
  }
}
