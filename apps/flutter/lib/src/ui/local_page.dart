// “本机”模式的界面（docs/ip/desktop.md 4.1）：内核没起来时的整页，和设置“通用”里的本机一组。

import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher.dart';

import '../desktop/kernel.dart';
import '../l10n/l10n.dart';
import '../protocol/wire.dart' show HostStatus;
import '../tool_client.dart' show ToolClient;
import 'common.dart';
import 'context_review.dart';
import 'model_form.dart';
import 'pricing.dart';
import 'shell/settings.dart';
import 'workspace_backup.dart';

/// 用系统的文件管理器打开目录。
Future<void> _openFolder(BuildContext context, String path) async {
  final messenger = ScaffoldMessenger.maybeOf(context);
  final ok = await launchUrl(Uri.directory(path)).catchError((Object _) => false);
  if (!ok) messenger?.showSnackBar(SnackBar(content: Text(tr('打不开 {path}', {'path': path}))));
}

String _stateLabel(KernelState s) => switch (s) {
  KernelState.starting => tr('正在启动'),
  KernelState.running => tr('在运行'),
  KernelState.stopping => tr('正在停止'),
  KernelState.stopped => tr('停着'),
  KernelState.failed => tr('没起来'),
};

/// 选了“在这台电脑上用”、内核还没起来或起不来时的整页。
class LocalPage extends StatelessWidget {
  const LocalPage({super.key});

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final kernel = state.kernel!;
    final theme = Theme.of(context);
    final failure = kernel.failure;
    final busy = kernel.state != KernelState.failed && kernel.state != KernelState.stopped;
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(24),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 480),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (busy) ...[
                    const Center(child: SizedBox.square(dimension: 28, child: CircularProgressIndicator())),
                    const SizedBox(height: 16),
                    Text(_stateLabel(kernel.state), textAlign: TextAlign.center, style: theme.textTheme.titleMedium),
                  ] else ...[
                    Text(tr('本机内核没在运行'), style: theme.textTheme.headlineSmall),
                    if (failure != null) ...[
                      const SizedBox(height: 12),
                      SelectableText(failure.message, style: TextStyle(color: theme.colorScheme.error)),
                      if (failure.detail.isNotEmpty) ...[
                        const SizedBox(height: 12),
                        Container(
                          constraints: const BoxConstraints(maxHeight: 180),
                          padding: const EdgeInsets.all(12),
                          decoration: BoxDecoration(
                            color: theme.colorScheme.surfaceContainerHighest,
                            borderRadius: BorderRadius.circular(8),
                          ),
                          child: SingleChildScrollView(
                            child: SelectableText(failure.detail, style: theme.textTheme.bodySmall),
                          ),
                        ),
                      ],
                    ],
                    const SizedBox(height: 24),
                    if (failure?.code == 'model_key_missing') ...[
                      FilledButton(
                        key: const ValueKey('fix-model'),
                        onPressed: () => showModelForm(context),
                        child: Text(tr('填模型 key')),
                      ),
                      const SizedBox(height: 12),
                      OutlinedButton(onPressed: kernel.restart, child: Text(tr('重启'))),
                    ] else ...[
                      FilledButton(onPressed: kernel.restart, child: Text(tr('重启'))),
                      const SizedBox(height: 12),
                      OutlinedButton(onPressed: () => showModelForm(context), child: Text(tr('换模型或 key'))),
                    ],
                    const SizedBox(height: 12),
                    OutlinedButton(onPressed: () => _openFolder(context, kernel.logs), child: Text(tr('打开日志'))),
                  ],
                  const SizedBox(height: 12),
                  TextButton(onPressed: state.leaveThisComputer, child: Text(tr('改为连接已有主机'))),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// 设置“通用”里，本机模式代替“主机”“这台设备”“断开”三组。
class LocalSettings extends StatelessWidget {
  const LocalSettings({super.key});

  Future<void> _leave(BuildContext context) async {
    final ok = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(tr('改为连接已有主机？')),
        content: Text(tr('这台电脑上的员工会停下来。数据留在本机，以后还能切回来。')),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: Text(tr('取消'))),
          FilledButton(onPressed: () => Navigator.pop(context, true), child: Text(tr('停下并切换'))),
        ],
      ),
    );
    if (ok == true && context.mounted) {
      Navigator.of(context).pop();
      await AppScope.read(context).leaveThisComputer();
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final kernel = state.kernel!;
    return SettingsGroup(
      title: tr('本机'),
      children: [
        SettingsRow(
          label: tr('模型'),
          detail: state.model?.slot ?? tr('还没选'),
          trailing: OutlinedButton(
            key: const ValueKey('change-model'),
            onPressed: () => showModelForm(context),
            child: Text(tr('换模型或 key')),
          ),
        ),
        SettingsRow(
          label: tr('模型价格与预算'),
          detail:
              state.pricingError ??
              (state.pricing == null ? tr('正在核对价格…') : tr('已核对 {n} 个岗位的每日预算', {'n': state.pricing!.budgets.length})),
          trailing: OutlinedButton(
            key: const ValueKey('manage-prices'),
            onPressed: !state.connected
                ? null
                : () async {
                    try {
                      await state.managePrices((view) async => context.mounted ? editPrices(context, view) : null);
                    } catch (e) {
                      if (context.mounted) ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('$e')));
                    }
                  },
            child: Text(tr('管理价格')),
          ),
        ),
        if (state.model case final m? when state.connected && state.unpriced(m.slot))
          SettingsRow(label: tr('每日预算'), detail: tr('没登记价格：岗位的每日预算不生效，花费没有上限')),
        SettingsRow(label: tr('团队上下文'), detail: tr('员工提的修改，在浏览器里的审核页批准'), trailing: const ContextReviewButton()),
        SettingsRow(label: tr('内核'), trailing: ValuePill(_stateLabel(kernel.state))),
        SettingsRow(label: tr('内核版本'), trailing: ValuePill(kernel.ready?.version ?? '—')),
        if (defaultTargetPlatform == TargetPlatform.windows)
          if (state.toolClient case final client?) _HostUsage(key: ObjectKey(kernel.ready), client: client),
        SettingsRow(
          label: tr('工作区备份与迁移'),
          detail: tr('完整备份或恢复对话、员工、记忆、团队上下文和工作目录（不含模型 key 和工具凭据）'),
          trailing: Wrap(
            spacing: 8,
            runSpacing: 8,
            children: [
              OutlinedButton(
                key: const ValueKey('workspace-backup'),
                onPressed: state.connected ? () => showWorkspaceBackupDialog(context) : null,
                child: Text(tr('备份…')),
              ),
              OutlinedButton(
                key: const ValueKey('workspace-restore'),
                onPressed: state.connected ? () => showWorkspaceRestoreDialog(context) : null,
                child: Text(tr('恢复…')),
              ),
            ],
          ),
        ),
        SettingsRow(
          label: tr('数据目录'),
          detail: kernel.home,
          trailing: OutlinedButton(onPressed: () => _openFolder(context, kernel.home), child: Text(tr('打开'))),
        ),
        SettingsRow(
          label: tr('日志'),
          trailing: OutlinedButton(onPressed: () => _openFolder(context, kernel.logs), child: Text(tr('打开日志'))),
        ),
        SettingsRow(
          label: tr('重启内核'),
          detail: tr('等员工做完手上这一轮再重启，最多 60 秒'),
          trailing: OutlinedButton(
            onPressed: kernel.state == KernelState.running ? kernel.restart : null,
            child: Text(tr('重启')),
          ),
        ),
        SettingsRow(
          label: tr('改为连接已有主机'),
          trailing: OutlinedButton(onPressed: () => _leave(context), child: Text(tr('切换'))),
        ),
      ],
    );
  }
}

/// 只在设置页可见时采样。内核重启会换掉整个组件，旧进程迟到的结果不会显示。
class _HostUsage extends StatefulWidget {
  const _HostUsage({required super.key, required this.client});

  final ToolClient client;

  @override
  State<_HostUsage> createState() => _HostUsageState();
}

class _HostUsageState extends State<_HostUsage> {
  Timer? _timer;
  HostStatus? _status;

  @override
  void initState() {
    super.initState();
    unawaited(_refresh());
  }

  Future<void> _refresh() async {
    HostStatus? status;
    try {
      status = await widget.client.hostStatus();
    } on Exception {
      // 旧内核或断线，清掉上一次的值，稍后再试。
      status = null;
    }
    if (!mounted) return;
    setState(() => _status = status);
    _timer = Timer(const Duration(seconds: 15), _refresh);
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  String _usage(num? used, num? total) {
    if (used == null || total == null || total <= 0 || used < 0 || used > total) return '—';
    const gib = 1 << 30;
    return '${(used / gib).toStringAsFixed(1)} / ${(total / gib).toStringAsFixed(1)} GiB';
  }

  @override
  Widget build(BuildContext context) {
    final s = _status;
    final cpu = s?.cpuPercent;
    return Column(
      children: [
        SettingsRow(label: 'CPU', trailing: ValuePill(cpu == null ? '—' : '$cpu%')),
        SettingsRow(label: tr('物理内存'), trailing: ValuePill(_usage(s?.memUsedBytes, s?.memTotalBytes))),
        SettingsRow(label: tr('数据目录所在磁盘'), trailing: ValuePill(_usage(s?.diskUsedBytes, s?.diskTotalBytes))),
      ],
    );
  }
}
