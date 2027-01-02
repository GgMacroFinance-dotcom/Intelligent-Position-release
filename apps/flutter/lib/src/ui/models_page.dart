import 'package:flutter/material.dart';

import '../desktop/model_setup.dart';
import '../l10n/l10n.dart';
import 'common.dart';
import 'model_form.dart';
import 'org_editor.dart';
import 'pricing.dart';
import 'shell/settings.dart';

class ModelsPage extends StatelessWidget {
  const ModelsPage({super.key});

  Future<void> _prices(BuildContext context) async {
    final state = AppScope.read(context);
    try {
      if (state.localMode) {
        await state.managePrices((view) async => context.mounted ? editPrices(context, view) : null);
      } else if (state.hostManagementClient case final client?) {
        final host = state.host;
        final view = await client.hostPrices();
        if (context.mounted &&
            !state.localMode &&
            state.connected &&
            state.isAdmin &&
            state.node == null &&
            identical(state.host, host)) {
          await editPrices(context, view, readOnly: true);
        }
      }
    } catch (e) {
      if (context.mounted) showError(context, '$e');
    }
  }

  Future<void> _setDefault(BuildContext context, ModelSetup setup) async {
    final state = AppScope.read(context);
    if (!state.localMode || state.model?.endpoint == setup.endpoint) return;
    try {
      await state.useModel(
        setup,
        replacingEndpoint: setup.endpoint,
        makeDefault: true,
        review: (view) async => context.mounted ? editPrices(context, view, switching: true) : null,
      );
    } catch (e) {
      if (context.mounted) showError(context, '$e');
    }
  }

  Future<void> _remove(BuildContext context, ModelSetup setup) async {
    final state = AppScope.read(context);
    final active = state.model;
    if (active == null || active.endpoint == setup.endpoint) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(tr('移除端点 {name}？', {'name': setup.endpoint})),
        content: Text(tr('使用此端点的岗位将改用可用的模型。保存前会重新检查预算。')),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context), child: Text(tr('取消'))),
          FilledButton(onPressed: () => Navigator.pop(context, true), child: Text(tr('移除'))),
        ],
      ),
    );
    if (confirmed != true || !context.mounted || !state.localMode || state.model != active) return;
    try {
      await state.useModel(
        active,
        replacingEndpoint: active.endpoint,
        removeEndpoint: setup.endpoint,
        review: (view) async => context.mounted ? editPrices(context, view, switching: true) : null,
      );
    } catch (e) {
      if (context.mounted) showError(context, '$e');
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final local = state.localMode;
    final canShowPrices = state.connected && (local || state.hostManagementClient != null && state.node == null);
    return ListView(
      children: [
        SettingsGroup(
          title: tr('模型'),
          children: [
            if (!local) Text(tr('主机端点和价格由 ip.yaml 管理。此页可查看模型，并调整岗位分配。')),
            if (!local && state.node != null) Text(tr('请直连主机查看它的工具和价格。')),
            if (local) ...[
              Text(tr('保存的模型端点可同时使用。导入岗位找不到原端点时使用默认模型。')),
              for (final setup in state.localModels)
                ListTile(
                  key: ValueKey('saved-model-${setup.endpoint}'),
                  contentPadding: EdgeInsets.zero,
                  title: Text(setup.slot),
                  subtitle: Text(
                    [
                      if (state.model?.endpoint == setup.endpoint) tr('本机默认模型'),
                      tr(setup.provider.label),
                      if (setup.provider.custom) setup.baseUrl,
                    ].join(' · '),
                  ),
                  trailing: Wrap(
                    children: [
                      if (state.model?.endpoint != setup.endpoint)
                        IconButton(
                          key: ValueKey('set-default-model-${setup.endpoint}'),
                          tooltip: tr('设为默认'),
                          onPressed: state.connected ? () => _setDefault(context, setup) : null,
                          icon: const Icon(Icons.star_outline),
                        ),
                      IconButton(
                        key: ValueKey('edit-model-${setup.endpoint}'),
                        tooltip: tr('编辑'),
                        onPressed: state.connected ? () => showModelForm(context, initial: setup) : null,
                        icon: const Icon(Icons.edit_outlined),
                      ),
                      if (state.model?.endpoint != setup.endpoint)
                        IconButton(
                          key: ValueKey('remove-model-${setup.endpoint}'),
                          tooltip: tr('移除'),
                          onPressed: state.connected ? () => _remove(context, setup) : null,
                          icon: const Icon(Icons.delete_outline),
                        ),
                    ],
                  ),
                ),
              Align(
                alignment: Alignment.centerLeft,
                child: OutlinedButton.icon(
                  key: const ValueKey('add-model-endpoint'),
                  onPressed: state.connected ? () => showModelForm(context, add: true) : null,
                  icon: const Icon(Icons.add),
                  label: Text(tr('配置模型端点')),
                ),
              ),
              if (state.pricingError case final error?) Text(error),
            ],
            Align(
              alignment: Alignment.centerLeft,
              child: TextButton(
                key: const ValueKey('model-page-prices'),
                onPressed: canShowPrices ? () => _prices(context) : null,
                child: Text(local ? tr('管理价格') : tr('查看主机价格与预算')),
              ),
            ),
            if (state.modelSlots.isEmpty) Text(tr('暂无可显示的模型。')),
            for (final endpoint in state.modelSlots)
              ExpansionTile(
                key: ValueKey('endpoint-${endpoint.name}'),
                tilePadding: EdgeInsets.zero,
                title: Text(endpoint.name),
                children: [
                  for (final m in endpoint.models)
                    ListTile(
                      contentPadding: EdgeInsets.zero,
                      title: Text(m.model),
                      subtitle: Text(m.priced ? tr('配了价格') : tr('未登记价格')),
                    ),
                ],
              ),
          ],
        ),
        if (state.roles.isNotEmpty)
          SettingsGroup(
            title: tr('岗位模型'),
            children: [
              for (final role in state.roles)
                ListTile(
                  key: ValueKey('role-model-${role.id}'),
                  contentPadding: EdgeInsets.zero,
                  title: Text(role.displayName),
                  subtitle: Text(
                    [
                      role.model,
                      if (role.escalateModel case final slot?) tr('升级模型：{model}', {'model': slot}),
                    ].join(' · '),
                  ),
                  trailing: state.canEditOrg
                      ? IconButton(
                          tooltip: tr('编辑'),
                          onPressed: () => showRoleEditor(context, role),
                          icon: const Icon(Icons.edit_outlined),
                        )
                      : null,
                ),
            ],
          ),
      ],
    );
  }
}
