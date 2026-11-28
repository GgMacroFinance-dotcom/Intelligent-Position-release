// 连上主机后的主界面：待办、星图、对话、任务、岗位，“我”放在顶栏右上角（宽屏在导航栏底部）。
// 窄屏导航在底部，宽屏在左边。

import 'package:flutter/material.dart';

import '../l10n/l10n.dart';
import '../protocol/client.dart';
import 'chat_page.dart';
import 'common.dart';
import 'inbox_page.dart';
import 'me_page.dart';
import 'roles_page.dart';
import 'shell/desktop_shell.dart';
import 'shell/tokens.dart';
import 'star_map_page.dart';
import 'tasks_page.dart';

/// 导航挪到左边的最小宽度，和网页控制台的窄屏断点一样。
const double kWideNav = 720;

/// 各页在导航里的位置。底部导航最多放 5 个，“我”用得少，放到顶栏。
const int kTabInbox = 0, kTabStars = 1, kTabChat = 2, kTabTasks = 3, kTabRoles = 4;

class HomePage extends StatefulWidget {
  const HomePage({super.key});

  @override
  State<HomePage> createState() => _HomePageState();
}

class _HomePageState extends State<HomePage> {
  /// 先打开待办（手机首页，apps-plan Q-6）。
  int _tab = kTabInbox;

  bool _threadOpen = false;

  void _openThread(String threadId) {
    final state = AppScope.read(context);
    state.openThread(threadId);
    _showChat();
  }

  /// 去对话页看现在打开着的对话（星图气泡里点“在对话页打开”）。
  void _showChat() {
    setState(() {
      _tab = kTabChat;
      _threadOpen = true;
    });
  }

  void _newChat() {
    AppScope.read(context).startNewChat();
    _showChat();
  }

  /// 岗位页点“和 X 对话”：开一个发给这位员工的新对话。
  void _chatWith(String agentId) {
    final state = AppScope.read(context);
    state.startNewChat();
    state.chooseAgent(agentId);
    _showChat();
  }

  void _openMe() => Navigator.of(context).push(
    MaterialPageRoute<void>(
      builder: (_) => Scaffold(
        appBar: AppBar(title: Text(tr('我'))),
        body: const MePage(),
      ),
    ),
  );

  /// 点了系统通知：去那个对话，没有对话的去“待办”（F-16）。推进去的页面（“我”、报告）先关掉。
  void _handlePendingOpen() {
    final state = AppScope.read(context);
    if (state.pendingOpen == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final open = state.takePendingOpen();
      if (open == null) return;
      Navigator.of(context).popUntil((r) => r.isFirst);
      final (threadId,) = open;
      if (threadId == null) {
        setState(() => _tab = kTabInbox);
      } else {
        _openThread(threadId);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    // 宽窗口先只有黑底和左下角“我”、连接状态（设计重构，2026-11-24 维护者定）；手机和窄窗口还是下面原来的导航。
    final state0 = AppScope.read(context);
    if (MediaQuery.sizeOf(context).width >= Sizes.shellMin) {
      // 点通知要去的对话记下来：窗口变窄退回原来的导航时直接打开它。
      return DesktopShell(
        onOpenThread: (id) {
          state0.openThread(id);
          _tab = kTabChat;
          _threadOpen = true;
        },
      );
    }
    final state = AppScope.of(context);
    _handlePendingOpen();
    final wide = MediaQuery.sizeOf(context).width >= kWideNav;
    final badge = state.inboxCount;
    Widget inboxIcon(IconData icon) => Badge(isLabelVisible: badge > 0, label: Text('$badge'), child: Icon(icon));
    final pages = [
      InboxPage(onOpenThread: _openThread),
      StarMapPage(onOpenChat: _showChat),
      ChatPage(
        active: _tab == kTabChat,
        threadOpen: _threadOpen,
        onOpenThread: _openThread,
        onNewChat: _newChat,
        onShowDetail: _showChat,
        onBack: () => setState(() => _threadOpen = false),
      ),
      TasksPage(onOpenThread: _openThread),
      RolesPage(onChat: _chatWith),
    ];
    final titles = [tr('待办'), tr('星图'), tr('对话'), tr('任务'), tr('岗位')];
    final icons = [
      (inboxIcon(Icons.inbox_outlined), inboxIcon(Icons.inbox)),
      (const Icon(Icons.auto_awesome_outlined), const Icon(Icons.auto_awesome)),
      (const Icon(Icons.chat_bubble_outline), const Icon(Icons.chat_bubble)),
      (const Icon(Icons.task_alt_outlined), const Icon(Icons.task_alt)),
      (const Icon(Icons.groups_outlined), const Icon(Icons.groups)),
    ];
    final me = IconButton(tooltip: tr('我'), onPressed: _openMe, icon: const Icon(Icons.account_circle_outlined));
    final body = Column(
      children: [
        const ConnectionBanner(),
        Expanded(
          child: IndexedStack(
            index: _tab,
            // 看不见的页不跑动画：星图的星星不闪、不公转，也不耗电。
            children: [for (final (i, p) in pages.indexed) TickerMode(enabled: i == _tab, child: p)],
          ),
        ),
      ],
    );
    final phoneDetail = !wide && _tab == kTabChat && _threadOpen;
    return Scaffold(
      appBar: wide || _tab == kTabStars || phoneDetail ? null : AppBar(title: Text(titles[_tab]), actions: [me]),
      body: SafeArea(
        bottom: wide || phoneDetail,
        child: Row(
          children: [
            if (wide) ...[
              NavigationRail(
                selectedIndex: _tab,
                labelType: NavigationRailLabelType.all,
                onDestinationSelected: (i) => setState(() => _tab = i),
                trailing: Expanded(
                  child: Align(
                    alignment: Alignment.bottomCenter,
                    child: Padding(padding: const EdgeInsets.only(bottom: 12), child: me),
                  ),
                ),
                destinations: [
                  for (final (i, (icon, selected)) in icons.indexed)
                    NavigationRailDestination(icon: icon, selectedIcon: selected, label: Text(titles[i])),
                ],
              ),
              const VerticalDivider(width: 1),
            ],
            Expanded(child: body),
          ],
        ),
      ),
      floatingActionButton: !wide && !phoneDetail && _tab == kTabChat
          ? FloatingActionButton(tooltip: tr('新对话'), onPressed: _newChat, child: const Icon(Icons.edit))
          : null,
      bottomNavigationBar: wide || phoneDetail
          ? null
          : NavigationBar(
              selectedIndex: _tab,
              onDestinationSelected: (i) => setState(() => _tab = i),
              destinations: [
                for (final (i, (icon, selected)) in icons.indexed)
                  NavigationDestination(icon: icon, selectedIcon: selected, label: titles[i]),
              ],
            ),
    );
  }
}

/// 没连上、被拒绝、协议版本不一致时顶上的一行。
class ConnectionBanner extends StatelessWidget {
  const ConnectionBanner({super.key});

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
        tr('正在连接 {host}…', {'host': state.host?.address.text ?? ''}),
        false,
      ),
      _ when state.status == ConnStatus.closed => (tr('连接断开了，正在重连…'), false),
      _ when state.loadError != null => (state.loadError, true),
      _ => (null, false),
    };
    if (text == null) return const SizedBox.shrink();
    return Material(
      color: bad ? scheme.errorContainer : scheme.secondaryContainer,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
        child: Row(
          children: [
            Expanded(
              child: Text(text, style: TextStyle(color: bad ? scheme.onErrorContainer : scheme.onSecondaryContainer)),
            ),
            if (state.rejected != null)
              TextButton(onPressed: () => AppScope.read(context).forgetHost(), child: Text(tr('重新配对'))),
          ],
        ),
      ),
    );
  }
}
