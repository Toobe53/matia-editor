// H-10：12 种白名单面板的只读渲染器（H7：只按 kind 白名单渲染，
// 不执行描述符里的命令/代码/URL；命令与绑定只作为惰性文本显示）。
import 'package:flutter/material.dart';

import '../screens/workspace_theme.dart';
import 'workspace_descriptor.dart';

/// 按白名单 kind 渲染一个面板（未知 kind 在解析阶段已被过滤）。
Widget buildWorkspacePanel(WorkspacePanel panel) {
  return Container(
    key: Key('matia-panel-${panel.id}'),
    decoration: BoxDecoration(
      color: kMatiaSurface,
      border: Border.all(color: kMatiaLine),
      borderRadius: BorderRadius.circular(8),
    ),
    padding: const EdgeInsets.all(10),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Row(
          children: <Widget>[
            Expanded(
              child: Text(
                panel.title ?? panel.id,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  fontSize: 13,
                  fontWeight: FontWeight.w600,
                  color: kMatiaInk,
                ),
              ),
            ),
            Container(
              key: Key('matia-panel-kind-${panel.kind}'),
              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
              decoration: BoxDecoration(
                color: kMatiaSide,
                border: Border.all(color: kMatiaLine),
                borderRadius: BorderRadius.circular(4),
              ),
              child: Text(
                panel.kind,
                style: const TextStyle(
                  fontSize: 11,
                  fontFamily: 'monospace',
                  color: kMatiaMuted,
                ),
              ),
            ),
          ],
        ),
        const SizedBox(height: 8),
        Expanded(child: _PanelBody(panel: panel)),
      ],
    ),
  );
}

class _PanelBody extends StatelessWidget {
  const _PanelBody({required this.panel});

  final WorkspacePanel panel;

  @override
  Widget build(BuildContext context) {
    switch (panel.kind) {
      case 'outline':
        return _outline();
      case 'canvas':
        return _canvas();
      case 'props':
        return _props();
      case 'list':
        return _list();
      case 'table':
        return _table();
      case 'form':
        return _form();
      case 'log':
        return _log();
      case 'preview':
        return _preview();
      case 'timeline':
        return _timeline();
      case 'answer-sheet':
        return _answerSheet();
      case 'stats':
        return _stats();
      case 'webview':
        return _webview();
      default:
        return const Center(child: Text('未知面板类型（插件需要更新）'));
    }
  }

  Widget _bindingText() {
    final String? binding = panel.bindingLabel;
    if (binding == null) {
      return const SizedBox.shrink();
    }
    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: Text(
        '绑定：$binding（只读）',
        style: const TextStyle(
          fontSize: 11,
          fontFamily: 'monospace',
          color: kMatiaFaint,
        ),
      ),
    );
  }

  Widget _outline() {
    final List<WorkspacePanelChild> items = panel.children;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _bindingText(),
        Expanded(
          child: ListView(
            padding: EdgeInsets.zero,
            children: <Widget>[
              if (items.isEmpty)
                const ListTile(
                  dense: true,
                  contentPadding: EdgeInsets.zero,
                  leading: Icon(Icons.account_tree_outlined, size: 16),
                  title: Text('只读大纲（fixture）', style: TextStyle(fontSize: 12)),
                )
              else
                for (final WorkspacePanelChild child in items)
                  ListTile(
                    dense: true,
                    contentPadding: EdgeInsets.zero,
                    leading: const Icon(Icons.label_outline, size: 16),
                    title: Text(
                      child.label ?? child.text ?? child.bind ?? child.kind,
                      style: const TextStyle(fontSize: 12),
                    ),
                  ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _canvas() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _bindingText(),
        Expanded(
          child: Container(
            key: const Key('matia-panel-canvas-readonly'),
            decoration: BoxDecoration(
              color: kMatiaSide,
              border: Border.all(color: kMatiaLine2),
              borderRadius: BorderRadius.circular(6),
            ),
            alignment: Alignment.center,
            child: const Text(
              '只读视图 + 覆盖层（宿主渲染）',
              style: TextStyle(fontSize: 12, color: kMatiaMuted),
            ),
          ),
        ),
      ],
    );
  }

  Widget _props() {
    final List<WorkspacePanelChild> rows = panel.children;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _bindingText(),
        if (rows.isEmpty)
          const Text(
            '（无属性，只读）',
            style: TextStyle(fontSize: 12, color: kMatiaMuted),
          )
        else
          for (final WorkspacePanelChild row in rows)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 2),
              child: Row(
                children: <Widget>[
                  Expanded(
                    child: Text(
                      row.label ?? row.bind ?? row.kind,
                      style: const TextStyle(fontSize: 12, color: kMatiaMuted),
                    ),
                  ),
                  Text(
                    row.bind ?? row.text ?? '',
                    style: const TextStyle(
                      fontSize: 11,
                      fontFamily: 'monospace',
                      color: kMatiaInk,
                    ),
                  ),
                ],
              ),
            ),
      ],
    );
  }

  Widget _list() {
    final List<WorkspacePanelChild> rows = panel.children;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _bindingText(),
        Expanded(
          child: ListView(
            padding: EdgeInsets.zero,
            children: <Widget>[
              if (rows.isEmpty)
                for (int i = 1; i <= 2; i++)
                  Padding(
                    padding: const EdgeInsets.symmetric(vertical: 4),
                    child: Text(
                      '列表项 $i（只读 fixture）',
                      style: const TextStyle(fontSize: 12),
                    ),
                  )
              else
                for (final WorkspacePanelChild row in rows)
                  Padding(
                    padding: const EdgeInsets.symmetric(vertical: 4),
                    child: Text(
                      row.label ?? row.bind ?? row.kind,
                      style: const TextStyle(fontSize: 12),
                    ),
                  ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _table() {
    final List<WorkspacePanelChild> rows = panel.children;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _bindingText(),
        Expanded(
          child: SingleChildScrollView(
            child: Table(
              border: TableBorder.all(color: kMatiaLine, width: 0.5),
              children: <TableRow>[
                const TableRow(
                  children: <Widget>[
                    Padding(
                      padding: EdgeInsets.all(4),
                      child: Text('字段', style: TextStyle(fontSize: 11)),
                    ),
                    Padding(
                      padding: EdgeInsets.all(4),
                      child: Text('绑定', style: TextStyle(fontSize: 11)),
                    ),
                  ],
                ),
                if (rows.isEmpty)
                  const TableRow(
                    children: <Widget>[
                      Padding(
                        padding: EdgeInsets.all(4),
                        child: Text(
                          '（只读 fixture）',
                          style: TextStyle(fontSize: 11),
                        ),
                      ),
                      Padding(
                        padding: EdgeInsets.all(4),
                        child: Text('—', style: TextStyle(fontSize: 11)),
                      ),
                    ],
                  )
                else
                  for (final WorkspacePanelChild row in rows)
                    TableRow(
                      children: <Widget>[
                        Padding(
                          padding: const EdgeInsets.all(4),
                          child: Text(
                            row.label ?? row.kind,
                            style: const TextStyle(fontSize: 11),
                          ),
                        ),
                        Padding(
                          padding: const EdgeInsets.all(4),
                          child: Text(
                            row.bind ?? row.command ?? row.text ?? '—',
                            style: const TextStyle(
                              fontSize: 11,
                              fontFamily: 'monospace',
                            ),
                          ),
                        ),
                      ],
                    ),
              ],
            ),
          ),
        ),
      ],
    );
  }

  Widget _form() {
    final List<WorkspacePanelChild> children = panel.children;
    return SingleChildScrollView(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          _bindingText(),
          if (children.isEmpty)
            const Text(
              '（空表单，只读）',
              style: TextStyle(fontSize: 12, color: kMatiaMuted),
            ),
          for (final WorkspacePanelChild child in children) ...<Widget>[
            if (child.kind == 'text')
              Padding(
                padding: const EdgeInsets.only(bottom: 6),
                child: TextField(
                  readOnly: true,
                  style: const TextStyle(fontSize: 12),
                  decoration: InputDecoration(
                    isDense: true,
                    labelText: child.label ?? '文本',
                    hintText: child.bind == null ? null : '绑定：${child.bind}',
                    border: const OutlineInputBorder(),
                  ),
                ),
              )
            else if (child.kind == 'list')
              Padding(
                padding: const EdgeInsets.only(bottom: 6),
                child: Text(
                  '${child.label ?? '列表'}：绑定 ${child.bind ?? '—'}（只读）',
                  style: const TextStyle(fontSize: 12),
                ),
              )
            else if (child.kind == 'button')
              Padding(
                padding: const EdgeInsets.only(bottom: 6),
                child: Tooltip(
                  message: '描述符不可执行命令：${child.command ?? '—'}',
                  child: FilledButton.tonal(
                    key: Key(
                      'matia-form-button-${child.label ?? child.command ?? 'btn'}',
                    ),
                    onPressed: null,
                    child: Text(child.label ?? '按钮'),
                  ),
                ),
              ),
          ],
        ],
      ),
    );
  }

  Widget _log() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _bindingText(),
        Expanded(
          child: Container(
            padding: const EdgeInsets.all(6),
            color: kMatiaSide,
            child: const Text(
              '（只读日志，暂无条目）',
              style: TextStyle(fontSize: 11, fontFamily: 'monospace'),
            ),
          ),
        ),
      ],
    );
  }

  Widget _preview() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _bindingText(),
        Expanded(
          child: Container(
            decoration: BoxDecoration(
              color: kMatiaSide,
              border: Border.all(color: kMatiaLine2),
              borderRadius: BorderRadius.circular(6),
            ),
            alignment: Alignment.center,
            child: const Column(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                Icon(Icons.description_outlined, size: 20, color: kMatiaMuted),
                SizedBox(height: 4),
                Text('页面预览（只读）', style: TextStyle(fontSize: 12)),
              ],
            ),
          ),
        ),
      ],
    );
  }

  Widget _timeline() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _bindingText(),
        const Text('只读时间轴（fixture）', style: TextStyle(fontSize: 12)),
        const SizedBox(height: 6),
        Row(
          children: <Widget>[
            for (int i = 0; i < 4; i++)
              Expanded(
                child: Container(
                  height: 14,
                  margin: const EdgeInsets.only(right: 4),
                  decoration: BoxDecoration(
                    color: i == 0 ? kMatiaAccentSoft : kMatiaSide,
                    border: Border.all(color: kMatiaLine2, width: 0.5),
                    borderRadius: BorderRadius.circular(2),
                  ),
                ),
              ),
          ],
        ),
      ],
    );
  }

  Widget _answerSheet() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _bindingText(),
        Expanded(
          child: ListView(
            padding: EdgeInsets.zero,
            children: const <Widget>[
              Text('第 1 题 · 单选（只读）', style: TextStyle(fontSize: 12)),
              Text('第 2 题 · 单选（只读）', style: TextStyle(fontSize: 12)),
              Text('第 3 题 · 填空（只读）', style: TextStyle(fontSize: 12)),
            ],
          ),
        ),
      ],
    );
  }

  Widget _stats() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _bindingText(),
        Wrap(
          spacing: 8,
          runSpacing: 8,
          children: const <Widget>[
            _StatChip(label: '题数', value: '—'),
            _StatChip(label: '难度', value: '—'),
            _StatChip(label: '来源', value: '只读 fixture'),
          ],
        ),
      ],
    );
  }

  Widget _webview() {
    return Container(
      key: const Key('matia-webview-disabled'),
      decoration: BoxDecoration(
        color: kMatiaSide,
        border: Border.all(color: kMatiaLine2),
        borderRadius: BorderRadius.circular(6),
      ),
      padding: const EdgeInsets.all(8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          const Text(
            'webview 仅 M3 白名单域名启用（当前不启用，不加载 URL）',
            style: TextStyle(fontSize: 12, color: kMatiaWarn),
          ),
          const SizedBox(height: 4),
          if (panel.bindingLabel != null)
            Text(
              '来源：${panel.bindingLabel}（惰性文本，未访问）',
              style: const TextStyle(
                fontSize: 11,
                fontFamily: 'monospace',
                color: kMatiaFaint,
              ),
            ),
        ],
      ),
    );
  }
}

class _StatChip extends StatelessWidget {
  const _StatChip({required this.label, required this.value});

  final String label;
  final String value;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
      decoration: BoxDecoration(
        color: kMatiaSide,
        border: Border.all(color: kMatiaLine),
        borderRadius: BorderRadius.circular(4),
      ),
      child: Text(
        '$label：$value',
        style: const TextStyle(fontSize: 11, color: kMatiaInk),
      ),
    );
  }
}
