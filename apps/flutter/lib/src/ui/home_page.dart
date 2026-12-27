// 连上主机后的主界面：桌面、手机都是天穹外壳（DesktopShell，设计见 Re-Min 的 #74、#85）。
// 2026-12-01 维护者定手机也照桌面复刻（F-28），原来手机上的五标签导航和旧星图页删掉了；
// 手机竖屏的排布在外壳里按宽度切换（Sizes.compactMax）。

import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../l10n/l10n.dart';
import '../protocol/client.dart';
import 'common.dart';
import 'shell/desktop_shell.dart';
import 'shell/system_bars.dart';
import 'skin/skin.dart';

class HomePage extends StatelessWidget {
  const HomePage({super.key});

  @override
  Widget build(BuildContext context) {
    final pad = MediaQuery.paddingOf(context);
    final keyboard = MediaQuery.viewInsetsOf(context).bottom;
    return ValueListenableBuilder<AppSkin>(
      valueListenable: appSkin,
      builder: (context, skin, child) =>
          SkySystemBars(topSky: skin.palette.sky.first, bottomSky: skin.palette.sky.last, child: child!),
      child: Stack(
        children: [
          const Positioned.fill(child: DesktopShell()),
          // 被主机拒绝、协议版本对不上、加载出错时浮在底栏上面的一条（正在连接、断开了底栏左下角已经写着）。
          Positioned(
            left: 16,
            right: 16,
            bottom: math.max(pad.bottom + 108, keyboard + 12),
            child: const Center(child: ConnectionBanner(problemsOnly: true)),
          ),
        ],
      ),
    );
  }
}

/// 没连上、被拒绝、协议版本不一致时顶上的一行。
class ConnectionBanner extends StatelessWidget {
  const ConnectionBanner({super.key, this.problemsOnly = false});

  /// 只在出了要人处理的问题（被拒绝、版本不一致、加载出错）时显示，圆角卡片样式。
  final bool problemsOnly;

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final scheme = Theme.of(context).colorScheme;
    final (String? text, bool bad) = switch (state) {
      _ when state.rejected != null => (state.rejected!.message, true),
      _ when state.outdated => (
        tr('主机的协议版本是 {serverProtocol}，这个 App 说的是 {kProtocol}：请把 App 和主机升到同一版', {
          'serverProtocol': state.serverProtocol,
          'kProtocol': kProtocol,
        }),
        true,
      ),
      _ when state.status == ConnStatus.connecting => (
        tr('正在连接 {host}…', {'host': state.localMode ? state.hostLabel : state.host?.address.text ?? ''}),
        false,
      ),
      _ when state.status == ConnStatus.closed => (tr('连接断开了，正在重连…'), false),
      _ when state.loadError != null => (state.loadError, true),
      _ => (null, false),
    };
    if (text == null || (problemsOnly && !bad)) return const SizedBox.shrink();
    return Material(
      key: const ValueKey('connection-banner'),
      color: bad ? scheme.errorContainer : scheme.secondaryContainer,
      borderRadius: problemsOnly ? BorderRadius.circular(16) : null,
      elevation: problemsOnly ? 6 : 0,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
        child: Row(
          children: [
            Expanded(
              child: Text(text, style: TextStyle(color: bad ? scheme.onErrorContainer : scheme.onSecondaryContainer)),
            ),
            if (state.rejected != null && state.localMode)
              TextButton(onPressed: () => state.kernel?.restart(), child: Text(tr('重启内核')))
            else if (state.rejected != null)
              TextButton(onPressed: () => AppScope.read(context).forgetHost(), child: Text(tr('重新配对'))),
          ],
        ),
      ),
    );
  }
}
