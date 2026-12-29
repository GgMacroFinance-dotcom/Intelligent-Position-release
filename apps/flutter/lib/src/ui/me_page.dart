// 这台设备的通知设置和锁屏推送开关，放在设置的“通知”一页（shell/settings.dart）。
// 原来手机上的“我”页 2026-12-01 随旧导航删掉了（F-28），主机、设备、权限、断开在设置“通用”。

import 'package:flutter/material.dart';

import '../app_state.dart';
import '../l10n/l10n.dart';
import '../product.dart';
import '../push/lock_push.dart';
import '../protocol/client.dart';
import '../protocol/models.dart';
import 'common.dart';

/// 明早 8 点（本地时间）。
int nextMorning(DateTime now) {
  var d = DateTime(now.year, now.month, now.day, 8);
  if (!d.isAfter(now)) d = d.add(const Duration(days: 1));
  return d.millisecondsSinceEpoch;
}

/// 这台设备的通知设置（F-16），和网页控制台“设备与通知”页的一样，存在主机上（m2-spec D-32）。
class NotifySection extends StatelessWidget {
  const NotifySection({super.key});

  Future<void> _save(BuildContext context, AppState state, NotifySettings next) async {
    try {
      await state.saveNotify(next);
    } on RequestError catch (e) {
      if (context.mounted) showError(context, tr('保存通知设置失败：{e}', {'e': e}));
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final s = state.notify;
    final theme = Theme.of(context);
    final header = Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
      child: Text(state.me?.device != null ? tr('这台设备的通知') : tr('通知'), style: theme.textTheme.titleMedium),
    );
    if (s == null) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          header,
          ListTile(subtitle: Text(state.connected ? tr('主机没有通知设置（版本太旧），请升级主机。') : tr('连上主机后才能改。'))),
        ],
      );
    }
    void save(NotifySettings next) => _save(context, state, next);
    final now = DateTime.now();
    final until = s.muteUntilMs;
    final muted = until != null && until > now.millisecondsSinceEpoch;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        header,
        if (state.notificationsAllowed == false)
          ListTile(
            leading: Icon(Icons.notifications_off_outlined, color: theme.colorScheme.error),
            title: Text(tr('系统没允许这个 App 发通知')),
            subtitle: Text(tr('在系统设置里给 {app} 打开通知，或者点右边再问一次。', {'app': kProductName})),
            trailing: TextButton(onPressed: state.askNotificationPermission, child: Text(tr('再问一次'))),
          ),
        ListTile(
          title: Text(tr('通知哪些事')),
          trailing: DropdownButton<NotifyLevel>(
            value: s.level,
            onChanged: (v) => v == null ? null : save(s.copyWith(level: v)),
            items: [for (final l in NotifyLevel.values) DropdownMenuItem(value: l, child: Text(l.label))],
          ),
        ),
        SwitchListTile(
          title: Text(tr('通知里显示内容预览')),
          subtitle: Text(tr('密钥会打码')),
          value: s.preview,
          onChanged: (v) => save(s.copyWith(preview: v)),
        ),
        if (state.lockPush case final push?) LockPushTile(push: push),
        ListTile(
          title: Text(muted ? tr('静音到 {time}', {'time': formatTime(until)}) : tr('静音')),
          subtitle: Wrap(
            spacing: 8,
            children: muted
                ? [TextButton(onPressed: () => save(s.copyWith(clearMute: true)), child: Text(tr('取消静音')))]
                : [
                    TextButton(
                      onPressed: () =>
                          save(s.copyWith(muteUntilMs: now.add(const Duration(hours: 1)).millisecondsSinceEpoch)),
                      child: Text(tr('静音 1 小时')),
                    ),
                    TextButton(
                      onPressed: () => save(s.copyWith(muteUntilMs: nextMorning(now))),
                      child: Text(tr('静音到明早 8 点')),
                    ),
                  ],
          ),
        ),
        if (state.roles.isNotEmpty) ...[
          Padding(padding: EdgeInsets.fromLTRB(16, 8, 16, 0), child: Text(tr('这些岗位的事要通知：'))),
          for (final r in state.roles)
            CheckboxListTile(
              title: Text(r.name ?? r.id),
              value: !s.mutedRoles.contains(r.id),
              onChanged: (on) => save(
                s.copyWith(
                  mutedRoles: on == true ? s.mutedRoles.where((id) => id != r.id).toList() : [...s.mutedRoles, r.id],
                ),
              ),
            ),
        ],
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
          child: Text(
            tr('要我处理的：审批卡、员工提问、一轮失败、任务受阻。“全部”另外包括员工回复和任务完成。App 在前台时不弹。') +
                (state.lockPush == null ? tr('这个版本没有锁屏推送：App 被系统关掉、手机锁屏以后收不到。') : '') +
                (state.me?.device == null ? tr('用共用令牌连上的共用这一份设置。') : ''),
            style: theme.textTheme.bodySmall,
          ),
        ),
      ],
    );
  }
}

/// 锁屏推送的开关（F-21）。
class LockPushTile extends StatelessWidget {
  const LockPushTile({super.key, required this.push});

  final LockPush push;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: push,
    builder: (context, _) {
      final state = AppScope.of(context);
      final (String subtitle, bool? value) = switch (push.state) {
        LockPushState.unavailable => (tr('这个版本没有配系统推送'), null),
        LockPushState.off => (
          state.notificationsAllowed == false ? tr('系统没允许这个 App 发通知') : tr('App 被系统关掉、锁屏以后收不到'),
          false,
        ),
        LockPushState.registering => (tr('正在登记…'), true),
        LockPushState.on => (tr('App 被系统关掉、锁屏以后也能收到。内容经推送中转加密送达，中转看不到'), true),
        LockPushState.failed => (tr('登记失败：{error}', {'error': push.error ?? ''}), true),
      };
      return SwitchListTile(
        title: Text(tr('锁屏推送')),
        subtitle: Text(subtitle),
        value: value ?? false,
        onChanged: value == null || !state.connected ? null : (on) => state.setLockPush(on),
      );
    },
  );
}
