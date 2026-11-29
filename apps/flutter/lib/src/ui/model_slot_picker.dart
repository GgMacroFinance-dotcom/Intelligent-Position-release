// 从主机配的模型里挑一个填进输入框（m2-spec D-53，桌面外壳后端适配清单第 14 项）。
//
// 只在管理设备连着会回 `list_model_slots` 的主机时出现；日常设备、旧主机、没连上时不显示，照旧手填
// `<端点>/<模型>`。列表里只有端点名、模型名、配没配价格和谁在用，不含地址和密钥。

import 'package:flutter/material.dart';

import '../l10n/l10n.dart';
import '../protocol/models.dart';
import 'common.dart';

class ModelSlotPicker extends StatelessWidget {
  const ModelSlotPicker({super.key, required this.controller, this.color, this.onPicked});

  final TextEditingController controller;
  final Color? color;

  /// 选了以后（已经填进 [controller]）。
  final VoidCallback? onPicked;

  @override
  Widget build(BuildContext context) {
    final slots = AppScope.of(context).modelSlots;
    if (slots.isEmpty) return const SizedBox.shrink();
    return PopupMenuButton<String>(
      key: const ValueKey('model-slot-picker'),
      tooltip: tr('从主机配的模型里挑'),
      padding: EdgeInsets.zero,
      icon: Icon(Icons.arrow_drop_down_circle_outlined, size: 18, color: color),
      onSelected: (model) {
        controller.text = model;
        controller.selection = TextSelection.collapsed(offset: model.length);
        onPicked?.call();
      },
      itemBuilder: (context) => [for (final e in slots) ..._items(context, e)],
    );
  }

  List<PopupMenuEntry<String>> _items(BuildContext context, ModelEndpoint e) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant);
    final header = [
      e.name,
      if (e.images) tr('能看图'),
      if (e.maxConcurrency != null) tr('同时 {n} 个', {'n': e.maxConcurrency}),
    ].join(' · ');
    return [
      PopupMenuItem<String>(enabled: false, height: 28, child: Text(header, style: theme.textTheme.labelSmall)),
      if (e.models.isEmpty)
        PopupMenuItem<String>(
          enabled: false,
          height: 32,
          child: Text(tr('没列出模型，照 {name}/<模型> 手填', {'name': e.name}), style: muted),
        ),
      for (final m in e.models)
        PopupMenuItem<String>(
          value: m.model,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(m.model),
              Text(_note(m), style: muted),
            ],
          ),
        ),
    ];
  }

  static String _note(ModelSlotInfo m) => [
    m.priced ? tr('配了价格') : tr('没配价格，设了预算的岗位不能用'),
    if (m.roles.isNotEmpty) tr('岗位在用：{ids}', {'ids': m.roles.join('、')}),
    if (m.agents.isNotEmpty) tr('小兵在用：{ids}', {'ids': m.agents.join('、')}),
  ].join(' · ');
}
