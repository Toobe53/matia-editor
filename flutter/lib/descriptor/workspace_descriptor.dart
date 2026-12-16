// H-10 / MIG-2-a：`matia.workspace/1` 工作区描述符解析（H7 声明式，只认白名单）。
//
// 规格：docs/dev/plugin-capability-model.md §4.2 / §4.3 与 docs/dev/plugin-ui-extension.md
// 的严格校验口径（错误码沿用 MT-7001 结构非法 / MT-7025 超限，不新增码表）。
//
// 边界（H5/H7）：
// - 只做"把 JSON 解析成类型化数据 + 白名单校验"，不做业务判断；
// - 不执行描述符里的任何代码/命令/URL，命令与绑定的 String 只作为**惰性文本**保存；
// - 未知字段/未知类型：忽略 + 记入 warnings + UI 提示"插件需要更新"，不崩溃；
// - 非法结构 / 超限：整份拒绝（返回 error），不抛未捕获异常。
import 'dart:convert';

/// 面板类型白名单（12 种，顺序钉死；多一种都要走 ADR）。
const List<String> kWorkspacePanelKinds = <String>[
  'outline',
  'canvas',
  'props',
  'list',
  'table',
  'form',
  'log',
  'preview',
  'timeline',
  'answer-sheet',
  'stats',
  'webview',
];

/// 表单子项白名单（`form.children[].kind`；示例见 §4.2）。
const List<String> kWorkspaceChildKinds = <String>['text', 'list', 'button'];

/// 结构非法（MT-7001）。
const String kWorkspaceInvalidCode = 'MT-7001';

/// 超限（MT-7025）：>64 KiB / 深度 >8 / 面板 >32 / 字符串 >256。
const String kWorkspaceTooLargeCode = 'MT-7025';

/// 描述符校验界限（plugin-capability-model.md §4.2）。
class WorkspaceLimits {
  const WorkspaceLimits._();

  static const int maxBytes = 64 * 1024;
  static const int maxDepth = 8;
  static const int maxPanels = 32;
  static const int maxStringLength = 256;
}

/// 描述符被拒绝的原因（整份拒收）。
class WorkspaceDescriptorError implements Exception {
  const WorkspaceDescriptorError(this.code, this.message);

  /// `MT-7001` 或 `MT-7025`。
  final String code;
  final String message;

  @override
  String toString() => '$code $message';
}

/// 布局列：`width` 是整数像素或 `"1fr"`，`panel` 指向 `panels` 里的 id。
class WorkspaceColumn {
  const WorkspaceColumn({required this.panel, required this.width});

  final String panel;
  final Object width; // int 或 String（"1fr" 等）
}

/// 面板里的声明式子项（`form.children[]`）。
class WorkspacePanelChild {
  const WorkspacePanelChild({
    required this.kind,
    this.label,
    this.bind,
    this.command,
    this.text,
  });

  final String kind;
  final String? label;
  final String? bind;
  final String? command;
  final String? text;
}

/// 一个通过白名单校验的面板。
class WorkspacePanel {
  const WorkspacePanel({
    required this.id,
    required this.kind,
    this.title,
    this.source,
    this.bind,
    this.children = const <WorkspacePanelChild>[],
  });

  final String id;
  final String kind;
  final String? title;
  final String? source;
  final String? bind;
  final List<WorkspacePanelChild> children;

  /// 只读绑定说明（来源/绑定其一），用于占位文本。
  String? get bindingLabel => source ?? bind;
}

class WorkspaceMenuItem {
  const WorkspaceMenuItem({
    required this.menu,
    required this.label,
    required this.command,
  });

  final String menu;
  final String label;
  final String command;
}

class WorkspaceKeybinding {
  const WorkspaceKeybinding({required this.key, required this.command});

  final String key;
  final String command;
}

class WorkspaceDataRef {
  const WorkspaceDataRef({
    required this.id,
    required this.uri,
    required this.mode,
  });

  final String id;

  /// 只允许 `plugin://` 方案；其它一律被忽略（不执行 URL）。
  final String uri;
  final String mode;
}

/// 校验通过的工作区描述符（纯数据，无任何可执行句柄）。
class WorkspaceDescriptor {
  const WorkspaceDescriptor({
    required this.id,
    required this.label,
    required this.dir,
    required this.columns,
    required this.panels,
    required this.menus,
    required this.keybindings,
    required this.data,
    required this.warnings,
  });

  final String id;
  final String label;
  final String dir;
  final List<WorkspaceColumn> columns;
  final Map<String, WorkspacePanel> panels;
  final List<WorkspaceMenuItem> menus;
  final List<WorkspaceKeybinding> keybindings;
  final List<WorkspaceDataRef> data;

  /// 被忽略的未知字段/未知类型（UI 据此提示"插件需要更新"）。
  final List<String> warnings;

  bool get needsUpdateHint => warnings.isNotEmpty;
}

/// 解析结果：要么 [descriptor] 非空，要么 [error] 非空。
class WorkspaceParseResult {
  const WorkspaceParseResult._({this.descriptor, this.error});

  /// 构造一个"被拒绝"的结果（供加载资产失败时使用）。
  factory WorkspaceParseResult.failure(WorkspaceDescriptorError error) =>
      WorkspaceParseResult._(error: error);

  final WorkspaceDescriptor? descriptor;
  final WorkspaceDescriptorError? error;

  bool get isValid => descriptor != null && error == null;

  List<String> get warnings => descriptor?.warnings ?? const <String>[];
}

/// 解析并校验 `matia.workspace/1` 描述符文本。永不抛异常。
WorkspaceParseResult parseWorkspaceDescriptor(String source) {
  final int byteLength = utf8.encode(source).length;
  if (byteLength > WorkspaceLimits.maxBytes) {
    return const WorkspaceParseResult._(
      error: WorkspaceDescriptorError(
        kWorkspaceTooLargeCode,
        '描述符超过 64 KiB 上限',
      ),
    );
  }
  final Object? decoded;
  try {
    decoded = jsonDecode(source);
  } catch (e) {
    return WorkspaceParseResult._(
      error: WorkspaceDescriptorError(kWorkspaceInvalidCode, '描述符不是合法 JSON：$e'),
    );
  }
  if (decoded is! Map<String, Object?>) {
    return const WorkspaceParseResult._(
      error: WorkspaceDescriptorError(kWorkspaceInvalidCode, '描述符顶层必须是对象'),
    );
  }
  final String? limitProblem = _checkLimits(decoded);
  if (limitProblem != null) {
    return WorkspaceParseResult._(
      error: WorkspaceDescriptorError(kWorkspaceTooLargeCode, limitProblem),
    );
  }
  final List<String> warnings = <String>[];
  final String? schema = _readString(decoded['schema']);
  if (schema != 'matia.workspace/1') {
    return const WorkspaceParseResult._(
      error: WorkspaceDescriptorError(
        kWorkspaceInvalidCode,
        'schema 必须是 matia.workspace/1',
      ),
    );
  }
  _warnUnknownKeys(
    decoded,
    const <String>{
      'schema',
      'id',
      'label',
      'layout',
      'panels',
      'menus',
      'keybindings',
      'data',
    },
    '顶层',
    warnings,
  );
  final String? id = _readString(decoded['id']);
  final String? label = _readString(decoded['label']);
  if (id == null || label == null) {
    return const WorkspaceParseResult._(
      error: WorkspaceDescriptorError(
        kWorkspaceInvalidCode,
        'id 与 label 必须是非空字符串',
      ),
    );
  }
  final Object? panelsRaw = decoded['panels'];
  if (panelsRaw is! Map<String, Object?>) {
    return const WorkspaceParseResult._(
      error: WorkspaceDescriptorError(kWorkspaceInvalidCode, 'panels 必须是对象'),
    );
  }
  final Object? layoutRaw = decoded['layout'];
  if (layoutRaw is! Map<String, Object?>) {
    return const WorkspaceParseResult._(
      error: WorkspaceDescriptorError(kWorkspaceInvalidCode, 'layout 必须是对象'),
    );
  }
  _warnUnknownKeys(
    layoutRaw,
    const <String>{'dir', 'columns'},
    'layout',
    warnings,
  );
  final String dir = _readString(layoutRaw['dir']) ?? 'ltr';
  final Object? columnsRaw = layoutRaw['columns'];
  if (columnsRaw is! List<Object?>) {
    return const WorkspaceParseResult._(
      error: WorkspaceDescriptorError(
        kWorkspaceInvalidCode,
        'layout.columns 必须是数组',
      ),
    );
  }

  final Map<String, WorkspacePanel> panels = <String, WorkspacePanel>{};
  for (final MapEntry<String, Object?> entry in panelsRaw.entries) {
    final String panelId = entry.key;
    final Object? value = entry.value;
    if (value is! Map<String, Object?>) {
      return WorkspaceParseResult._(
        error: WorkspaceDescriptorError(
          kWorkspaceInvalidCode,
          '面板 $panelId 必须是对象',
        ),
      );
    }
    _warnUnknownKeys(
      value,
      const <String>{'kind', 'title', 'source', 'bind', 'children'},
      '面板 $panelId',
      warnings,
    );
    final String? kind = _readString(value['kind']);
    if (kind == null || !kWorkspacePanelKinds.contains(kind)) {
      warnings.add('面板 $panelId 的类型 ${kind ?? '（缺失）'} 未知：插件需要更新（已忽略）');
      continue;
    }
    final List<WorkspacePanelChild> children = <WorkspacePanelChild>[];
    final Object? childrenRaw = value['children'];
    if (childrenRaw != null) {
      if (childrenRaw is! List<Object?>) {
        return WorkspaceParseResult._(
          error: WorkspaceDescriptorError(
            kWorkspaceInvalidCode,
            '面板 $panelId 的 children 必须是数组',
          ),
        );
      }
      for (final Object? item in childrenRaw) {
        if (item is! Map<String, Object?>) {
          warnings.add('面板 $panelId 的子项不是对象：插件需要更新（已忽略）');
          continue;
        }
        _warnUnknownKeys(
          item,
          const <String>{'kind', 'label', 'bind', 'command', 'text'},
          '面板 $panelId 子项',
          warnings,
        );
        final String? childKind = _readString(item['kind']);
        if (childKind == null || !kWorkspaceChildKinds.contains(childKind)) {
          warnings.add(
            '面板 $panelId 的子项类型 ${childKind ?? '（缺失）'} 未知：插件需要更新（已忽略）',
          );
          continue;
        }
        children.add(
          WorkspacePanelChild(
            kind: childKind,
            label: _readString(item['label']),
            bind: _readString(item['bind']),
            command: _readString(item['command']),
            text: _readString(item['text']),
          ),
        );
      }
    }
    panels[panelId] = WorkspacePanel(
      id: panelId,
      kind: kind,
      title: _readString(value['title']),
      source: _readString(value['source']),
      bind: _readString(value['bind']),
      children: children,
    );
  }

  final List<WorkspaceColumn> columns = <WorkspaceColumn>[];
  for (final Object? columnRaw in columnsRaw) {
    if (columnRaw is! Map<String, Object?>) {
      return const WorkspaceParseResult._(
        error: WorkspaceDescriptorError(
          kWorkspaceInvalidCode,
          'layout.columns 元素必须是对象',
        ),
      );
    }
    _warnUnknownKeys(
      columnRaw,
      const <String>{'width', 'panel'},
      'layout 列',
      warnings,
    );
    final String? panelRef = _readString(columnRaw['panel']);
    final Object widthRaw = columnRaw['width'] ?? '1fr';
    final Object width;
    if (widthRaw is int) {
      width = widthRaw;
    } else if (widthRaw is String) {
      width = widthRaw;
    } else {
      return const WorkspaceParseResult._(
        error: WorkspaceDescriptorError(kWorkspaceInvalidCode, '列宽必须是整数或字符串'),
      );
    }
    if (panelRef == null) {
      return const WorkspaceParseResult._(
        error: WorkspaceDescriptorError(kWorkspaceInvalidCode, '列必须引用 panel'),
      );
    }
    if (!panels.containsKey(panelRef)) {
      warnings.add('layout 引用的面板 $panelRef 不存在或类型未知：插件需要更新（已忽略该列）');
      continue;
    }
    columns.add(WorkspaceColumn(panel: panelRef, width: width));
  }
  if (panels.isEmpty) {
    return const WorkspaceParseResult._(
      error: WorkspaceDescriptorError(kWorkspaceInvalidCode, '描述符没有任何白名单面板'),
    );
  }
  if (columns.isEmpty) {
    return const WorkspaceParseResult._(
      error: WorkspaceDescriptorError(
        kWorkspaceInvalidCode,
        'layout.columns 没有可渲染的列',
      ),
    );
  }

  final List<WorkspaceMenuItem> menus = <WorkspaceMenuItem>[];
  for (final Object? raw in _readList(
    decoded['menus'],
    'menus',
    const <String>{'menu', 'label', 'command'},
    warnings,
    '菜单项',
  )) {
    final Map<String, Object?> map = raw! as Map<String, Object?>;
    final String? command = _readString(map['command']);
    if (command == null) {
      warnings.add('菜单项缺少 command：插件需要更新（已忽略）');
      continue;
    }
    menus.add(
      WorkspaceMenuItem(
        menu: _readString(map['menu']) ?? '',
        label: _readString(map['label']) ?? command,
        command: command,
      ),
    );
  }
  final List<WorkspaceKeybinding> keybindings = <WorkspaceKeybinding>[];
  for (final Object? raw in _readList(
    decoded['keybindings'],
    'keybindings',
    const <String>{'key', 'command'},
    warnings,
    '快捷键',
  )) {
    final Map<String, Object?> map = raw! as Map<String, Object?>;
    final String? key = _readString(map['key']);
    final String? command = _readString(map['command']);
    if (key == null || command == null) {
      warnings.add('快捷键缺少 key/command：插件需要更新（已忽略）');
      continue;
    }
    keybindings.add(WorkspaceKeybinding(key: key, command: command));
  }
  final List<WorkspaceDataRef> data = <WorkspaceDataRef>[];
  for (final Object? raw in _readList(
    decoded['data'],
    'data',
    const <String>{'id', 'uri', 'mode'},
    warnings,
    '数据源',
  )) {
    final Map<String, Object?> map = raw! as Map<String, Object?>;
    final String? dataId = _readString(map['id']);
    final String? uri = _readString(map['uri']);
    if (dataId == null || uri == null) {
      warnings.add('数据源缺少 id/uri：插件需要更新（已忽略）');
      continue;
    }
    if (!uri.startsWith('plugin://')) {
      warnings.add('数据源 $dataId 的 URI 非 plugin:// 方案：插件需要更新（已忽略，不执行 URL）');
      continue;
    }
    data.add(
      WorkspaceDataRef(
        id: dataId,
        uri: uri,
        mode: _readString(map['mode']) ?? 'read',
      ),
    );
  }

  return WorkspaceParseResult._(
    descriptor: WorkspaceDescriptor(
      id: id,
      label: label,
      dir: dir,
      columns: columns,
      panels: panels,
      menus: menus,
      keybindings: keybindings,
      data: data,
      warnings: List<String>.unmodifiable(warnings),
    ),
  );
}

Iterable<Object?> _readList(
  Object? raw,
  String key,
  Set<String> allowed,
  List<String> warnings,
  String what,
) sync* {
  if (raw == null) {
    return;
  }
  if (raw is! List<Object?>) {
    warnings.add('$key 不是数组：插件需要更新（已忽略）');
    return;
  }
  for (final Object? item in raw) {
    if (item is! Map<String, Object?>) {
      warnings.add('$what 不是对象：插件需要更新（已忽略）');
      continue;
    }
    _warnUnknownKeys(item, allowed, what, warnings);
    yield item;
  }
}

void _warnUnknownKeys(
  Map<String, Object?> map,
  Set<String> allowed,
  String where,
  List<String> warnings,
) {
  for (final String key in map.keys) {
    if (!allowed.contains(key)) {
      warnings.add('$where 的未知字段「$key」已忽略（插件需要更新）');
    }
  }
}

String? _readString(Object? value) {
  if (value is String && value.isNotEmpty) {
    return value;
  }
  return null;
}

String? _checkLimits(Object? root) {
  if (_depth(root) > WorkspaceLimits.maxDepth) {
    return '描述符嵌套深度超过 ${WorkspaceLimits.maxDepth}';
  }
  if (_longestString(root) > WorkspaceLimits.maxStringLength) {
    return '描述符字符串长度超过 ${WorkspaceLimits.maxStringLength} 字符';
  }
  if (root is Map<String, Object?>) {
    final Object? panels = root['panels'];
    if (panels is Map<String, Object?> &&
        panels.length > WorkspaceLimits.maxPanels) {
      return '面板数超过 ${WorkspaceLimits.maxPanels}';
    }
  }
  return null;
}

int _depth(Object? value) {
  if (value is Map<String, Object?>) {
    int max = 0;
    for (final Object? v in value.values) {
      final int d = _depth(v);
      if (d > max) {
        max = d;
      }
    }
    return 1 + max;
  }
  if (value is List<Object?>) {
    int max = 0;
    for (final Object? v in value) {
      final int d = _depth(v);
      if (d > max) {
        max = d;
      }
    }
    return 1 + max;
  }
  return 0;
}

int _longestString(Object? value) {
  if (value is String) {
    return value.length;
  }
  if (value is Map<String, Object?>) {
    int max = 0;
    for (final MapEntry<String, Object?> e in value.entries) {
      final int k = e.key.length;
      if (k > max) {
        max = k;
      }
      final int v = _longestString(e.value);
      if (v > max) {
        max = v;
      }
    }
    return max;
  }
  if (value is List<Object?>) {
    int max = 0;
    for (final Object? v in value) {
      final int d = _longestString(v);
      if (d > max) {
        max = d;
      }
    }
    return max;
  }
  return 0;
}
