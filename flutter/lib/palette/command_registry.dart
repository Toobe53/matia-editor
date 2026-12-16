// H-10：命令面板数据源——presenter registry 的只读 JSON 快照。
//
// 真源：crates/matia-presenter/src/commands.rs::registry()（230 条，顺序钉死）。
// 壳层只做展示与过滤，不执行命令（H5）；调用将在 H-14 经 ABI 接通。
import 'dart:convert';

import 'package:flutter/services.dart' show AssetBundle, rootBundle;

/// 命令面板资产路径（pubspec 已登记 assets/commands/）。
const String kCommandRegistryAsset = 'assets/commands/commands_registry.json';

class CommandRegistryError implements Exception {
  const CommandRegistryError(this.message);

  final String message;

  @override
  String toString() => 'CommandRegistryError($message)';
}

/// 一条内置命令（id / 标题键 / 分组）。
class CommandEntry {
  const CommandEntry({
    required this.id,
    required this.titleKey,
    required this.group,
  });

  final String id;
  final String titleKey;
  final String group;
}

/// 命令分组与条数。
class CommandGroupCount {
  const CommandGroupCount({required this.id, required this.count});

  final String id;
  final int count;
}

/// presenter registry 的只读模型。
class CommandRegistry {
  const CommandRegistry({
    required this.source,
    required this.count,
    required this.groups,
    required this.commands,
  });

  final String source;
  final int count;
  final List<CommandGroupCount> groups;
  final List<CommandEntry> commands;

  /// 从 JSON 文本解析；结构不符/条数不一致抛 [CommandRegistryError]。
  static CommandRegistry parse(String jsonText) {
    final Object? decoded;
    try {
      decoded = jsonDecode(jsonText);
    } catch (e) {
      throw CommandRegistryError('registry 不是合法 JSON：$e');
    }
    if (decoded is! Map<String, Object?>) {
      throw const CommandRegistryError('registry 顶层必须是对象');
    }
    if (decoded['schema'] != 'matia.command-registry/1') {
      throw const CommandRegistryError(
        'registry schema 必须是 matia.command-registry/1',
      );
    }
    final Object? countRaw = decoded['count'];
    final Object? commandsRaw = decoded['commands'];
    final Object? groupsRaw = decoded['groups'];
    if (countRaw is! int ||
        commandsRaw is! List<Object?> ||
        groupsRaw is! List<Object?>) {
      throw const CommandRegistryError('registry 缺少 count/commands/groups');
    }
    final List<CommandEntry> commands = <CommandEntry>[];
    for (final Object? item in commandsRaw) {
      if (item is! Map<String, Object?>) {
        throw const CommandRegistryError('commands 元素必须是对象');
      }
      final Object? id = item['id'];
      final Object? titleKey = item['title_key'];
      final Object? group = item['group'];
      if (id is! String || titleKey is! String || group is! String) {
        throw const CommandRegistryError('commands 元素缺少 id/title_key/group');
      }
      commands.add(CommandEntry(id: id, titleKey: titleKey, group: group));
    }
    if (commands.length != countRaw) {
      throw CommandRegistryError(
        'count=$countRaw 与 commands 条数 ${commands.length} 不一致',
      );
    }
    final List<CommandGroupCount> groups = <CommandGroupCount>[];
    int sum = 0;
    for (final Object? item in groupsRaw) {
      if (item is! Map<String, Object?>) {
        throw const CommandRegistryError('groups 元素必须是对象');
      }
      final Object? id = item['id'];
      final Object? n = item['count'];
      if (id is! String || n is! int) {
        throw const CommandRegistryError('groups 元素缺少 id/count');
      }
      groups.add(CommandGroupCount(id: id, count: n));
      sum += n;
    }
    if (sum != countRaw) {
      throw CommandRegistryError('groups 条数之和 $sum 与 count=$countRaw 不一致');
    }
    return CommandRegistry(
      source: decoded['source'] is String ? decoded['source']! as String : '',
      count: countRaw,
      groups: groups,
      commands: commands,
    );
  }

  /// 从资产加载（默认 `rootBundle`；测试可注入假 bundle 或直接用 [parse]）。
  static Future<CommandRegistry> load({AssetBundle? bundle}) async {
    final String text = await (bundle ?? rootBundle).loadString(
      kCommandRegistryAsset,
    );
    return parse(text);
  }

  /// 只读过滤：空查询返回全部，否则按 id/title_key/group 子串（大小写不敏感）匹配。
  List<CommandEntry> search(String query) {
    final String q = query.trim().toLowerCase();
    if (q.isEmpty) {
      return commands;
    }
    return commands
        .where(
          (CommandEntry c) =>
              c.id.toLowerCase().contains(q) ||
              c.titleKey.toLowerCase().contains(q) ||
              c.group.toLowerCase().contains(q),
        )
        .toList(growable: false);
  }
}
