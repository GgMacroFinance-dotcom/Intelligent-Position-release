// 设置弹窗（设计重构第一步，照 dusk bot 的设置）：左边分类，右边内容。
// 内容沿用原来“我”页和“管理”各页的控件，只是换了地方（features.txt Me-*、N-*、A-* 都还在）。
// “管理”下的四页只给“管理”权限的设备看。

import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../../desktop/shell.dart' show isDesktop;
import '../../desktop/update_check.dart';
import '../../l10n/l10n.dart';
import '../../protocol/client.dart';
import '../../product.dart';
import '../admin/devices_page.dart';
import '../admin/memory_page.dart';
import '../admin/rules_page.dart';
import '../admin/schedules_page.dart';
import '../common.dart';
import '../import_pack.dart';
import '../local_page.dart';
import '../me_page.dart';
import '../models_page.dart';
import '../skin/skin.dart';
import '../skin/skin_picker.dart';
import '../tools_page.dart';
import 'node_picker.dart';
import 'system_bars.dart';
import 'tokens.dart';

enum SettingsTab { general, importPack, models, tools, notify, appearance, devices, schedules, memory, rules, about }

/// 设置里的外观选择（浅色、深色、跟随系统），存在内存里。默认深色（2026-11-24 维护者定：背景默认是黑的）。
final themeChoice = ValueNotifier<ThemeMode>(ThemeMode.dark);

Future<void> showSettings(BuildContext context, {SettingsTab tab = SettingsTab.general}) {
  return showGeneralDialog<void>(
    context: context,
    barrierDismissible: true,
    barrierLabel: tr('关闭设置'),
    barrierColor: Shell.of(context).scrim,
    transitionDuration: Motion.dialog,
    pageBuilder: (_, _, _) => _SettingsDialog(initial: tab),
    // 统一的弹窗动效：上浮 6 像素、从 0.985 放大，同时淡入。
    transitionBuilder: (context, anim, _, child) {
      final t = CurvedAnimation(parent: anim, curve: Motion.curve);
      return FadeTransition(
        opacity: t,
        child: AnimatedBuilder(
          animation: t,
          builder: (_, c) => Transform.translate(
            offset: Offset(0, 6 * (1 - t.value)),
            child: Transform.scale(scale: 0.985 + 0.015 * t.value, child: c),
          ),
          child: child,
        ),
      );
    },
  );
}

class _SettingsDialog extends StatefulWidget {
  const _SettingsDialog({required this.initial});

  final SettingsTab initial;

  @override
  State<_SettingsDialog> createState() => _SettingsDialogState();
}

class _SettingsDialogState extends State<_SettingsDialog> {
  late SettingsTab _tab = widget.initial;

  /// 手机上一次只看一层：先看左边那张目录，点进去看那一页，顶上有返回。直接点开某一页的（比如通知）直接进那一页。
  late bool _compactBody = widget.initial != SettingsTab.general;

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final s = Shell.of(context);
    final size = MediaQuery.sizeOf(context);
    final admin = state.isAdmin;
    var tab = _tab;
    // 权限降成“日常”后，管理的几页不再显示。
    if (!admin &&
        (const {SettingsTab.devices, SettingsTab.schedules, SettingsTab.memory, SettingsTab.rules}.contains(tab) ||
            !state.localMode && (tab == SettingsTab.models || tab == SettingsTab.tools))) {
      tab = SettingsTab.general;
    }
    final compact = size.width < Sizes.compactMax;
    Widget item(SettingsTab t, IconData icon, String label) => _NavItem(
      icon: icon,
      label: label,
      selected: !compact && tab == t,
      onTap: () => setState(() {
        _tab = t;
        _compactBody = true;
      }),
    );
    final nav = ListView(
      padding: const EdgeInsets.fromLTRB(10, 18, 10, 18),
      children: [
        item(SettingsTab.general, Icons.tune, tr('通用')),
        if (state.localMode) item(SettingsTab.importPack, Icons.inventory_2_outlined, tr('导入')),
        if (admin || state.localMode) item(SettingsTab.models, Icons.memory_outlined, tr('模型')),
        if (admin && !state.localMode || state.localMode && state.localTools != null)
          item(SettingsTab.tools, Icons.extension_outlined, tr('工具')),
        item(SettingsTab.notify, Icons.notifications_none, tr('通知')),
        item(SettingsTab.appearance, Icons.palette_outlined, tr('外观')),
        if (admin) ...[
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 16, 10, 6),
            child: Text(tr('管理'), style: TextStyle(color: s.inkTertiary, fontSize: 12.5)),
          ),
          // 本机内核只听 127.0.0.1，别的设备连不上，不给配对。
          if (!state.localMode) item(SettingsTab.devices, Icons.devices_outlined, tr('设备')),
          item(SettingsTab.schedules, Icons.schedule_outlined, tr('定时任务')),
          item(SettingsTab.memory, Icons.psychology_outlined, tr('记忆')),
          item(SettingsTab.rules, Icons.alt_route, tr('路由规则')),
        ],
        const SizedBox(height: 16),
        item(SettingsTab.about, Icons.info_outline, tr('关于')),
      ],
    );
    if (compact) {
      final inBody = _compactBody;
      // 整屏盖住天穹：自带一个 ScaffoldMessenger，页面里弹的提示条（“已发出 · 打开对话”）显示在设置上面，不藏在后面。
      // 安卓侧滑返回：在子页时先退回设置目录，在目录页才关闭整个设置。
      return PopScope(
        canPop: !inBody,
        onPopInvokedWithResult: (didPop, _) {
          if (!didPop && inBody) setState(() => _compactBody = false);
        },
        child: SystemBars(
          brightness: Theme.of(context).brightness,
          child: ScaffoldMessenger(
            child: Scaffold(
              key: const ValueKey('settings-compact'),
              backgroundColor: s.menu,
              body: SafeArea(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Padding(
                      padding: const EdgeInsets.fromLTRB(4, 8, 8, 4),
                      child: Row(
                        children: [
                          if (inBody)
                            IconButton(
                              key: const ValueKey('settings-back'),
                              tooltip: tr('返回'),
                              onPressed: () => setState(() => _compactBody = false),
                              icon: Icon(Icons.chevron_left_rounded, color: s.inkSecondary),
                            )
                          else
                            const SizedBox(width: 12),
                          Expanded(
                            child: Text(
                              inBody ? _title(tab) : tr('设置'),
                              style: TextStyle(color: s.ink, fontSize: 17, fontWeight: FontWeight.w600),
                            ),
                          ),
                          IconButton(
                            tooltip: tr('关闭'),
                            onPressed: () => Navigator.of(context).pop(),
                            icon: Icon(Icons.close, size: 18, color: s.inkSecondary),
                          ),
                        ],
                      ),
                    ),
                    Expanded(
                      child: AnimatedSwitcher(
                        duration: Motion.fast,
                        child: inBody
                            ? KeyedSubtree(key: ValueKey(tab), child: _body(tab))
                            : KeyedSubtree(key: const ValueKey('settings-nav'), child: nav),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
    }
    final safe = MediaQuery.paddingOf(context);
    final shortLandscape = Sizes.isShortLandscape(size);
    final padH = math.max(24.0, math.max(safe.left, safe.right) + 8.0);
    final padTop = math.max(12.0, safe.top + 8.0);
    final padBot = math.max(12.0, safe.bottom + 8.0);
    final maxH = shortLandscape
        ? math.max(220.0, size.height - padTop - padBot)
        : (size.height - 48).clamp(400.0, double.infinity);
    return Center(
      child: Padding(
        padding: shortLandscape ? EdgeInsets.fromLTRB(padH, padTop, padH, padBot) : const EdgeInsets.all(24),
        child: ConstrainedBox(
          constraints: BoxConstraints(maxWidth: 1012, maxHeight: maxH),
          child: Material(
            color: s.menu,
            clipBehavior: Clip.antiAlias,
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(Radii.x3)),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                SizedBox(
                  width: 220,
                  child: Material(color: s.panel, child: nav),
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Padding(
                        padding: const EdgeInsets.fromLTRB(28, 18, 14, 6),
                        child: Row(
                          children: [
                            Expanded(
                              child: Text(
                                _title(tab),
                                style: TextStyle(color: s.ink, fontSize: 17, fontWeight: FontWeight.w600),
                              ),
                            ),
                            IconButton(
                              tooltip: tr('关闭'),
                              onPressed: () => Navigator.of(context).pop(),
                              icon: Icon(Icons.close, size: 18, color: s.inkSecondary),
                            ),
                          ],
                        ),
                      ),
                      Expanded(
                        child: AnimatedSwitcher(
                          duration: Motion.fast,
                          child: KeyedSubtree(key: ValueKey(tab), child: _body(tab)),
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  String _title(SettingsTab t) => switch (t) {
    SettingsTab.general => tr('通用'),
    SettingsTab.importPack => tr('导入'),
    SettingsTab.models => tr('模型'),
    SettingsTab.tools => tr('工具'),
    SettingsTab.notify => tr('通知'),
    SettingsTab.appearance => tr('外观'),
    SettingsTab.devices => tr('设备'),
    SettingsTab.schedules => tr('定时任务'),
    SettingsTab.memory => tr('记忆'),
    SettingsTab.rules => tr('路由规则'),
    SettingsTab.about => tr('关于'),
  };

  Widget _body(SettingsTab t) => switch (t) {
    // 本机还没有员工时，管理的几页没有东西可管，指到导入。
    SettingsTab.schedules when AppScope.of(context).noStaff => NoStaffHint(detail: tr('有了员工以后，在这里安排定时要做的事。')),
    SettingsTab.memory when AppScope.of(context).noStaff => NoStaffHint(detail: tr('有了员工以后，每个岗位记住的东西在这里看和改。')),
    SettingsTab.rules when AppScope.of(context).noStaff => NoStaffHint(detail: tr('有了员工以后，在这里定哪类消息交给谁。')),
    SettingsTab.general => const _GeneralPane(),
    SettingsTab.importPack => ListView(
      children: [
        SettingsGroup(title: tr('I.P. 包'), children: const [SizedBox(height: 8), ImportPanel()]),
        const _ExportGroup(),
      ],
    ),
    SettingsTab.models => const ModelsPage(),
    SettingsTab.tools => const ToolsPage(),
    SettingsTab.notify => ListView(
      padding: const EdgeInsets.symmetric(horizontal: 12),
      children: const [NotifySection()],
    ),
    SettingsTab.appearance => const _AppearancePane(),
    SettingsTab.devices => const DevicesPage(),
    SettingsTab.schedules => const SchedulesPage(),
    SettingsTab.memory => const MemoryPage(),
    SettingsTab.rules => const RulesPage(),
    SettingsTab.about => const _AboutPane(),
  };
}

class _NavItem extends StatelessWidget {
  const _NavItem({required this.icon, required this.label, required this.selected, required this.onTap});

  final IconData icon;
  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 2),
      child: Material(
        color: selected ? s.raised : Colors.transparent,
        borderRadius: BorderRadius.circular(10),
        child: InkWell(
          borderRadius: BorderRadius.circular(10),
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
            child: Row(
              children: [
                Icon(icon, size: 18, color: selected ? s.ink : s.inkSecondary),
                const SizedBox(width: 10),
                // 英文的分类名比中文长，放不下时截断，不撑破左栏。
                Flexible(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      color: selected ? s.ink : s.inkSecondary,
                      fontSize: 14,
                      fontWeight: selected ? FontWeight.w600 : FontWeight.w500,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// 设置里一组：灰色小标题，下面几行。
class SettingsGroup extends StatelessWidget {
  const SettingsGroup({super.key, required this.title, required this.children});

  final String title;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    // 手机上两边只留 16。
    final side = MediaQuery.sizeOf(context).width < Sizes.compactMax ? 16.0 : 28.0;
    return Padding(
      padding: EdgeInsets.fromLTRB(side, 14, side, 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.only(bottom: 4),
            child: Text(title, style: TextStyle(color: s.inkTertiary, fontSize: 12.5)),
          ),
          ...children,
        ],
      ),
    );
  }
}

/// 设置里的一行：左边名字（和说明），右边值或控件。
class SettingsRow extends StatelessWidget {
  const SettingsRow({super.key, required this.label, this.detail, this.trailing, this.onTap});

  final String label;
  final String? detail;
  final Widget? trailing;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    final row = Padding(
      padding: const EdgeInsets.symmetric(vertical: 11),
      child: Row(
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(label, style: TextStyle(color: s.ink, fontSize: 14)),
                if (detail != null) ...[
                  const SizedBox(height: 2),
                  Text(detail!, style: TextStyle(color: s.inkSecondary, fontSize: 12.5)),
                ],
              ],
            ),
          ),
          // 右边的值最多占一半宽，手机上长的值（主机地址）换行，不挤掉左边的名字。
          if (trailing != null) ...[
            const SizedBox(width: 12),
            Flexible(
              child: Align(alignment: Alignment.centerRight, child: trailing!),
            ),
          ],
        ],
      ),
    );
    return onTap == null ? row : InkWell(onTap: onTap, borderRadius: BorderRadius.circular(8), child: row);
  }
}

/// 右边一个灰底的值（像 dusk 的下拉按钮）。
class ValuePill extends StatelessWidget {
  const ValuePill(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
      decoration: BoxDecoration(color: s.card, borderRadius: BorderRadius.circular(999)),
      child: SelectableText(text, style: TextStyle(color: s.ink, fontSize: 13)),
    );
  }
}

class _GeneralPane extends StatelessWidget {
  const _GeneralPane();

  Future<void> _forget(BuildContext context) async {
    final ok = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(tr('断开并忘掉这台主机？')),
        content: Text(tr('这台设备的令牌会从本机删掉，要再连得重新配对。主机那边的设备记录还在，要在控制台“设备”页吊销。')),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: Text(tr('取消'))),
          FilledButton(onPressed: () => Navigator.pop(context, true), child: Text(tr('断开并忘掉'))),
        ],
      ),
    );
    if (ok == true && context.mounted) {
      Navigator.of(context).pop();
      await AppScope.read(context).forgetHost();
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final s = Shell.of(context);
    final host = state.host;
    final me = state.me;
    final status = switch (state.status) {
      ConnStatus.open => tr('已连接'),
      ConnStatus.connecting => tr('正在连接…'),
      ConnStatus.closed => state.rejected != null ? tr('被主机拒绝') : tr('断开了，正在重连'),
    };
    if (state.localMode) return ListView(children: const [LocalSettings()]);
    return ListView(
      children: [
        SettingsGroup(
          title: tr('主机'),
          children: [
            SettingsRow(label: tr('地址'), trailing: ValuePill(host?.address.text ?? '—')),
            SettingsRow(label: tr('连接'), trailing: ValuePill(status)),
            if (state.hasNodes)
              SettingsRow(
                label: tr('节点'),
                detail: tr('连的是总控：员工、对话、任务和新建的 Bot 都在选中的节点上'),
                trailing: NodePicker(textStyle: TextStyle(color: s.ink, fontSize: 13)),
              ),
            SettingsRow(
              label: tr('协议版本'),
              detail: state.outdated ? tr('不一致：请把 App 和主机升到同一版') : null,
              trailing: ValuePill(tr('App {app} · 主机 {host}', {'app': kProtocol, 'host': state.serverProtocol ?? '—'})),
            ),
          ],
        ),
        SettingsGroup(
          title: tr('这台设备'),
          children: [
            SettingsRow(label: tr('设备名'), trailing: ValuePill(me?.device?.name ?? host?.deviceName ?? '—')),
            SettingsRow(
              label: tr('权限'),
              detail: tr('路由规则、定时任务、记忆和设备管理要“管理”权限，在控制台“设备”页给'),
              trailing: ValuePill(me == null ? '—' : '${me.scope.label}${me.device == null ? tr('（共用令牌）') : ''}'),
            ),
          ],
        ),
        if (state.isAdmin) const _ExportGroup(),
        SettingsGroup(
          title: tr('断开'),
          children: [
            SettingsRow(
              label: tr('断开并忘掉这台主机'),
              detail: tr('本机的令牌会删掉，要再连得重新配对'),
              trailing: OutlinedButton(
                style: OutlinedButton.styleFrom(foregroundColor: s.danger),
                onPressed: host == null ? null : () => _forget(context),
                child: Text(tr('断开')),
              ),
            ),
          ],
        ),
      ],
    );
  }
}

/// 把这台主机的岗位、记忆和团队上下文装成 I.P. 包（desktop.md 5.2）。
class _ExportGroup extends StatelessWidget {
  const _ExportGroup();

  @override
  Widget build(BuildContext context) => SettingsGroup(
    title: tr('导出'),
    children: [
      SettingsRow(
        label: tr('导出 I.P. 包'),
        detail: tr('包里有内部的提示词、岗位记忆和团队资料。先看清楚有什么，再存成文件'),
        trailing: OutlinedButton(
          key: const ValueKey('export-pack'),
          onPressed: AppScope.of(context).connected ? () => showExportPack(context) : null,
          child: Text(tr('导出…')),
        ),
      ),
    ],
  );
}

class _AppearancePane extends StatelessWidget {
  const _AppearancePane();

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder(
      valueListenable: themeChoice,
      builder: (context, mode, _) => ListView(
        children: [
          SettingsGroup(
            title: tr('主题'),
            children: [
              SettingsRow(
                label: tr('浅色、深色'),
                detail: tr('跟随系统时，系统切换深色模式后这里也跟着变'),
                trailing: SegmentedButton<ThemeMode>(
                  showSelectedIcon: false,
                  segments: [
                    ButtonSegment(value: ThemeMode.system, label: Text(tr('跟随系统'))),
                    ButtonSegment(value: ThemeMode.light, label: Text(tr('浅色'))),
                    ButtonSegment(value: ThemeMode.dark, label: Text(tr('深色'))),
                  ],
                  selected: {mode},
                  onSelectionChanged: (v) => themeChoice.value = v.first,
                ),
              ),
            ],
          ),
          SettingsGroup(
            title: tr('语言'),
            children: [
              ValueListenableBuilder(
                valueListenable: appLanguage,
                builder: (context, lang, _) => SettingsRow(
                  label: tr('界面语言'),
                  detail: tr('主机发来的内容（员工的回复、报告、岗位名）不翻译，照原样显示'),
                  trailing: SegmentedButton<AppLanguage>(
                    showSelectedIcon: false,
                    segments: [
                      for (final l in AppLanguage.values)
                        ButtonSegment(
                          value: l,
                          label: Text(l.nativeName, key: ValueKey('language-${l.code}')),
                        ),
                    ],
                    selected: {lang},
                    onSelectionChanged: (v) => setLanguage(v.first),
                  ),
                ),
              ),
            ],
          ),
          if (availableSkins.length > 1)
            SettingsGroup(
              title: tr('主题皮肤'),
              children: const [Padding(padding: EdgeInsets.symmetric(vertical: 8), child: SkinPicker())],
            ),
        ],
      ),
    );
  }
}

class _AboutPane extends StatelessWidget {
  const _AboutPane();

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    return ListView(
      children: [
        SettingsGroup(
          title: appName,
          children: [
            Text(
              AppScope.of(context).localMode
                  ? tr('AI 原生组织架构：岗位由数字员工承担，人只在关键节点拍板。现在数字员工就在这台电脑上运行。')
                  : tr('AI 原生组织架构：岗位由数字员工承担，人只在关键节点拍板。这个 App 连你自己的主机（ip serve）。'),
              style: TextStyle(color: s.inkSecondary, fontSize: 13.5, height: 1.5),
            ),
            const SizedBox(height: 12),
            SettingsRow(label: tr('版本'), trailing: const ValuePill(kAppVersion)),
            if (isDesktop) const UpdateRow(),
            SettingsRow(label: tr('许可'), trailing: ValuePill('Apache-2.0')),
          ],
        ),
      ],
    );
  }
}

/// 查新版：点了才连 GitHub，有新版时给下载页的链接。
class UpdateRow extends StatefulWidget {
  const UpdateRow({super.key, this.check = checkForUpdate});

  final UpdateChecker check;

  @override
  State<UpdateRow> createState() => _UpdateRowState();
}

class _UpdateRowState extends State<UpdateRow> {
  bool _busy = false;
  String? _detail;
  NewRelease? _found;

  Future<void> _check() async {
    setState(() {
      _busy = true;
      _detail = null;
    });
    NewRelease? found;
    String detail;
    try {
      found = await widget.check();
      detail = found == null ? tr('已经是最新版') : tr('有新版 {version}', {'version': found.version});
    } on Exception {
      detail = tr('没查到，连不上 GitHub 或它没正常回复。过一会儿再试');
    }
    if (!mounted) return;
    setState(() {
      _busy = false;
      _found = found;
      _detail = detail;
    });
  }

  @override
  Widget build(BuildContext context) {
    final found = _found;
    return SettingsRow(
      label: tr('新版本'),
      detail: _busy ? tr('正在查…') : _detail ?? tr('点“检查”才会连 GitHub 查一次'),
      trailing: found != null
          ? TextButton(onPressed: () => openExternal(context, found.url), child: Text(tr('去下载')))
          : TextButton(onPressed: _busy ? null : _check, child: Text(tr('检查'))),
    );
  }
}
