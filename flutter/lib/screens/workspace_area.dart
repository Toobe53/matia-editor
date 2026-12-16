// H-10：七工作区（写作/图像/演示/交互/发布/设置/插件）——只做导航与只读 fixture 占位，
// 所有文档/排版业务留在 Rust（H5/H6）。
enum MatiaWorkspaceArea {
  editor(label: '写作', keyName: 'matia-ws-editor', title: '写作工作区'),
  image(label: '图像', keyName: 'matia-ws-image', title: '图像工作区'),
  motion(label: '演示', keyName: 'matia-ws-motion', title: '演示工作区'),
  interactive(label: '交互', keyName: 'matia-ws-interactive', title: '交互工作区'),
  publish(label: '发布', keyName: 'matia-ws-publish', title: '发布'),
  settings(label: '设置', keyName: 'matia-ws-settings', title: '设置 · 插件'),
  plugin(label: '插件', keyName: 'matia-ws-plugin', title: '插件工作区');

  const MatiaWorkspaceArea({
    required this.label,
    required this.keyName,
    required this.title,
  });

  final String label;
  final String keyName;
  final String title;

  /// 非写作/非插件工作区的只读 fixture 条目（后续由 ABI/五域数据替换）。
  List<String> get fixtureItems {
    switch (this) {
      case MatiaWorkspaceArea.image:
        return const <String>[
          '对象 · 12 类参数化图形库（fixture）',
          '620×470 画板 · 参数化斜面受力图（fixture）',
          '导出 SVG · TikZ（fixture）',
        ];
      case MatiaWorkspaceArea.motion:
        return const <String>[
          '12 页演示 · 760×428 舞台（fixture）',
          '动效属性 · 全局时序（fixture）',
          '.mdeck 单向发布（fixture）',
        ];
      case MatiaWorkspaceArea.interactive:
        return const <String>[
          '8 个交互点 · 试答页 Q2/Q3（fixture）',
          '3 张数据表（fixture）',
          '自定义逻辑 · H4 沙箱（fixture）',
        ];
      case MatiaWorkspaceArea.publish:
        return const <String>[
          '源 .mta + 三产物 + 同源校验（fixture）',
          'PDF 文稿 · 演示 .mdeck · 交互 .mdeck + .answers.json（fixture）',
          '验收指标 · SHA-256 可复现（fixture）',
        ];
      case MatiaWorkspaceArea.settings:
        return const <String>[
          '插件列表：自动编号 / 教辅题库 2.3.0 / GB-T 7714 / Excel 导入 / 本地示例（fixture）',
          '权限 · 安全边界 · 安装信息（fixture）',
          '真实运行时 S-20 未接',
        ];
      case MatiaWorkspaceArea.editor:
      case MatiaWorkspaceArea.plugin:
        return const <String>[];
    }
  }
}
