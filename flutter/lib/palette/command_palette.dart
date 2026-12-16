// H-10：命令面板（⌘K）——只读列出 presenter registry 的 230 条命令，
// 支持按 id/title_key/group 过滤；不执行命令（H5/H7）。
import 'package:flutter/material.dart';

import '../screens/workspace_theme.dart';
import 'command_registry.dart';

class CommandPalette extends StatefulWidget {
  const CommandPalette({
    super.key,
    required this.registry,
    required this.onClose,
  });

  final CommandRegistry registry;
  final VoidCallback onClose;

  @override
  State<CommandPalette> createState() => _CommandPaletteState();
}

class _CommandPaletteState extends State<CommandPalette> {
  String _query = '';

  @override
  Widget build(BuildContext context) {
    final List<CommandEntry> results = widget.registry.search(_query);
    return Container(
      key: const Key('matia-palette'),
      width: 560,
      constraints: const BoxConstraints(maxHeight: 420),
      decoration: BoxDecoration(
        color: kMatiaSurface,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: kMatiaLine),
        boxShadow: const <BoxShadow>[
          BoxShadow(
            color: Color(0x22000000),
            blurRadius: 18,
            offset: Offset(0, 6),
          ),
        ],
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Row(
            children: <Widget>[
              Expanded(
                child: TextField(
                  key: const Key('matia-palette-search'),
                  autofocus: true,
                  style: const TextStyle(fontSize: 13),
                  decoration: const InputDecoration(
                    isDense: true,
                    prefixIcon: Icon(Icons.search, size: 18),
                    hintText: '搜索命令 ID / 标题键 / 分组（只读）',
                    border: InputBorder.none,
                    contentPadding: EdgeInsets.symmetric(vertical: 12),
                  ),
                  onChanged: (String value) => setState(() => _query = value),
                ),
              ),
              IconButton(
                key: const Key('matia-palette-close'),
                icon: const Icon(Icons.close, size: 18),
                tooltip: '关闭（Esc）',
                onPressed: widget.onClose,
              ),
            ],
          ),
          const Divider(height: 1),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
            child: Row(
              children: <Widget>[
                Expanded(
                  child: Text(
                    '${results.length} / ${widget.registry.count} 条命令',
                    key: const Key('matia-palette-count'),
                    style: const TextStyle(fontSize: 11, color: kMatiaMuted),
                  ),
                ),
                const Text(
                  '只读 · 调用将在 H-14 接通',
                  style: TextStyle(fontSize: 11, color: kMatiaFaint),
                ),
              ],
            ),
          ),
          Flexible(
            child: ListView.builder(
              key: const Key('matia-palette-list'),
              shrinkWrap: true,
              itemCount: results.length,
              itemBuilder: (BuildContext context, int index) {
                final CommandEntry c = results[index];
                return ListTile(
                  key: Key('matia-palette-item-${c.id}'),
                  dense: true,
                  visualDensity: VisualDensity.compact,
                  leading: SizedBox(
                    width: 60,
                    child: Text(
                      c.group,
                      style: const TextStyle(
                        fontSize: 10,
                        fontFamily: 'monospace',
                        color: kMatiaFaint,
                      ),
                    ),
                  ),
                  title: Text(
                    c.id,
                    style: const TextStyle(
                      fontSize: 12,
                      fontFamily: 'monospace',
                    ),
                  ),
                  subtitle: Text(
                    c.titleKey,
                    style: const TextStyle(fontSize: 10, color: kMatiaFaint),
                  ),
                  trailing: const Text(
                    '只读',
                    style: TextStyle(fontSize: 10, color: kMatiaFaint),
                  ),
                  onTap: null,
                );
              },
            ),
          ),
        ],
      ),
    );
  }
}
