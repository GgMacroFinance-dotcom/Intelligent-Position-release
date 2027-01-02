// “设置 → 通用”里的本机工作区备份、恢复与换机迁移弹窗（docs/ip/desktop.md 4.3）。

import 'dart:async';

import 'package:flutter/material.dart';

import '../l10n/l10n.dart';
import '../workspace_backup.dart';
import 'common.dart';

Future<void> showWorkspaceBackupDialog(BuildContext context) =>
    showDialog<void>(context: context, builder: (_) => const _WorkspaceBackupDialog());

Future<void> showWorkspaceRestoreDialog(BuildContext context) =>
    showDialog<void>(context: context, builder: (_) => const _WorkspaceRestoreDialog());

class _WorkspaceBackupDialog extends StatefulWidget {
  const _WorkspaceBackupDialog();

  @override
  State<_WorkspaceBackupDialog> createState() => _WorkspaceBackupDialogState();
}

class _WorkspaceBackupDialogState extends State<_WorkspaceBackupDialog> {
  WorkspaceSummary? _summary;
  String? _error;
  String? _savedPath;
  bool _loading = true;
  bool _exporting = false;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    final client = AppScope.read(context).backupClient;
    if (client == null) {
      setState(() {
        _loading = false;
        _error = tr('还没连上主机');
      });
      return;
    }
    try {
      final summary = await client.summary();
      if (!mounted) return;
      setState(() {
        _loading = false;
        _summary = summary;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _loading = false;
        _error = '$e';
      });
    }
  }

  Future<void> _export() async {
    final state = AppScope.read(context);
    final client = state.backupClient;
    if (client == null) {
      setState(() => _error = tr('还没连上主机'));
      return;
    }
    setState(() {
      _exporting = true;
      _error = null;
      _savedPath = null;
    });
    try {
      final bytes = await client.exportBackup();
      if (!mounted) return;
      final saved = await state.saveBackup(suggestedBackupFileName(), bytes);
      if (!mounted) return;
      setState(() {
        _exporting = false;
        _savedPath = saved;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _exporting = false;
        _error = '$e';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = TextStyle(color: theme.hintColor, fontSize: 13);
    final summary = _summary;
    final busy = summary != null && summary.busyAgents.isNotEmpty;
    return AlertDialog(
      title: Text(tr('备份工作区')),
      content: SizedBox(
        width: 480,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(tr('完整备份当前电脑上的对话记录、岗位、员工、定时任务、记忆、团队上下文和工作目录，可用于恢复或换机迁移。')),
              const SizedBox(height: 8),
              Text(tr('备份不含系统安全存储里的模型 API key 和外部工具凭据；换机恢复后需要重新填写。'), style: muted),
              const SizedBox(height: 16),
              if (_loading) const LinearProgressIndicator(),
              if (summary != null) ...[
                Text(
                  tr('团队上下文 {ctx} 个文件，工作目录 {data} 个文件，约 {size}', {
                    'ctx': summary.contextFiles,
                    'data': summary.dataFiles,
                    'size': formatBackupSize(summary.totalBytes),
                  }),
                ),
                if (busy) ...[
                  const SizedBox(height: 8),
                  Text(
                    tr('员工 {names} 还在干活，等他们做完或停下再备份。', {'names': summary.busyAgents.join('、')}),
                    style: TextStyle(color: theme.colorScheme.error),
                  ),
                ],
              ],
              if (_exporting) ...[
                const SizedBox(height: 12),
                const LinearProgressIndicator(),
                const SizedBox(height: 6),
                Text(tr('正在打包工作区，请稍候…'), style: muted),
              ],
              if (_savedPath case final path?) ...[
                const SizedBox(height: 12),
                SelectableText(
                  tr('备份已保存到 {path}', {'path': path}),
                  key: const ValueKey('workspace-backup-saved'),
                  style: TextStyle(color: theme.colorScheme.primary),
                ),
              ],
              if (_error case final error?) ...[
                const SizedBox(height: 12),
                SelectableText(error, style: TextStyle(color: theme.colorScheme.error)),
              ],
            ],
          ),
        ),
      ),
      actions: [
        TextButton(onPressed: _exporting ? null : () => Navigator.pop(context), child: Text(tr('关闭'))),
        FilledButton(
          key: const ValueKey('workspace-backup-save'),
          onPressed: _loading || _exporting || summary == null || busy ? null : _export,
          child: Text(tr('导出备份')),
        ),
      ],
    );
  }
}

class _WorkspaceRestoreDialog extends StatefulWidget {
  const _WorkspaceRestoreDialog();

  @override
  State<_WorkspaceRestoreDialog> createState() => _WorkspaceRestoreDialogState();
}

class _WorkspaceRestoreDialogState extends State<_WorkspaceRestoreDialog> {
  RestorePreview? _preview;
  String? _fileName;
  String? _safetyBackup;
  String? _error;
  bool _busy = false;

  Future<void> _pick() async {
    final state = AppScope.read(context);
    final client = state.backupClient;
    if (client == null) {
      setState(() => _error = tr('还没连上主机'));
      return;
    }
    setState(() {
      _error = null;
      _safetyBackup = null;
    });
    final file = await state.pickBackup();
    if (file == null || !mounted) return;
    setState(() {
      _busy = true;
      _preview = null;
      _fileName = file.name;
      _error = null;
    });
    try {
      await inspectBackupFile(file);
      final preview = await client.previewRestore(file);
      if (!mounted) return;
      setState(() {
        _busy = false;
        _preview = preview;
      });
    } on FormatException catch (e) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = e.message;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = '$e';
      });
    }
  }

  Future<void> _confirm() async {
    final preview = _preview;
    final state = AppScope.read(context);
    final client = state.backupClient;
    if (preview == null || client == null) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final backupPath = await client.restore(preview.id);
      if (!mounted) return;
      if (state.localMode) await state.kernel!.restart();
      if (!mounted) return;
      setState(() {
        _busy = false;
        _preview = null;
        _safetyBackup = backupPath;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = '$e';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = TextStyle(color: theme.hintColor, fontSize: 13);
    final preview = _preview;
    return AlertDialog(
      title: Text(tr('恢复工作区')),
      content: SizedBox(
        width: 480,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(tr('从 .ipbak 备份文件完整恢复工作区，或将旧电脑的数据迁移到这台电脑。恢复前会自动备份当前工作区，完成后重启内核生效。')),
              const SizedBox(height: 8),
              Text(tr('恢复不会覆盖系统安全存储里的模型 API key 和外部工具凭据；换机迁移后请按需重新配置。'), style: muted),
              const SizedBox(height: 16),
              Align(
                alignment: Alignment.centerLeft,
                child: OutlinedButton(
                  key: const ValueKey('workspace-restore-pick'),
                  onPressed: _busy ? null : _pick,
                  child: Text(tr('选择备份文件')),
                ),
              ),
              if (_busy) ...[const SizedBox(height: 12), const LinearProgressIndicator()],
              if (preview != null) ...[
                const SizedBox(height: 12),
                Container(
                  key: const ValueKey('workspace-restore-preview'),
                  padding: const EdgeInsets.all(12),
                  decoration: BoxDecoration(
                    color: theme.colorScheme.surfaceContainerHighest,
                    borderRadius: BorderRadius.circular(8),
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      if (_fileName case final name?) Text(name, style: theme.textTheme.titleSmall),
                      const SizedBox(height: 4),
                      Text(
                        tr('导出时间：{time} · 版本 {version}', {
                          'time': formatTime(preview.exportedMs),
                          'version': preview.desktopVersion,
                        }),
                      ),
                      const SizedBox(height: 4),
                      Text(
                        tr('共 {files} 个文件（上下文 {ctx}，工作目录 {data}），约 {size}', {
                          'files': preview.fileCount,
                          'ctx': preview.contextFiles,
                          'data': preview.dataFiles,
                          'size': formatBackupSize(preview.totalBytes),
                        }),
                      ),
                      for (final note in preview.notes) ...[const SizedBox(height: 4), Text(note, style: muted)],
                    ],
                  ),
                ),
              ],
              if (_safetyBackup case final backup?) ...[
                const SizedBox(height: 12),
                SelectableText(
                  tr('恢复完成，内核已经重启。恢复前的原工作区备份在 {path}', {'path': backup}),
                  key: const ValueKey('workspace-restore-done'),
                  style: TextStyle(color: theme.colorScheme.primary),
                ),
              ],
              if (_error case final error?) ...[
                const SizedBox(height: 12),
                SelectableText(
                  error,
                  key: const ValueKey('workspace-restore-error'),
                  style: TextStyle(color: theme.colorScheme.error),
                ),
              ],
            ],
          ),
        ),
      ),
      actions: [
        TextButton(onPressed: _busy ? null : () => Navigator.pop(context), child: Text(tr('关闭'))),
        if (preview != null)
          FilledButton(
            key: const ValueKey('workspace-restore-confirm'),
            onPressed: _busy ? null : _confirm,
            child: Text(tr('恢复并重启内核')),
          ),
      ],
    );
  }
}
