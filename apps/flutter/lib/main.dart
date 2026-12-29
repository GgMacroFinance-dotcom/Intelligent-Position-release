// intelligent-position 的各平台 App（docs/ip/apps-plan.md 第 9 节）。

import 'dart:async';
import 'dart:io' show Platform;

import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import 'src/app_state.dart';
import 'src/desktop/autostart.dart';
import 'src/desktop/kernel.dart';
import 'src/desktop/shell.dart';
import 'src/l10n/l10n.dart';
import 'src/local_tools.dart';
import 'src/notifications.dart';
import 'src/product.dart';
import 'src/push/lock_push.dart';
import 'src/qr/scanner.dart';
import 'src/storage.dart';
import 'src/ui/common.dart';
import 'src/ui/connect_page.dart';
import 'src/ui/home_page.dart';
import 'src/ui/local_page.dart';
import 'src/ui/onboarding_page.dart';
import 'src/ui/shell/settings.dart' show themeChoice;
import 'src/ui/shell/system_bars.dart';
import 'src/ui/shell/tokens.dart';
import 'src/ui/skin/skin.dart';

/// “本机”模式的内核（docs/ip/desktop.md 4.1）；这个平台或安装包没有时为 null。
KernelSupervisor? _kernel(ModelKeyStore keys, LocalTools tools) {
  // 只有桌面版（ToC）带内核；ToB 的 App 只连主机。
  if (!kPersonal || !isDesktop) return null;
  final executable = bundledKernelPath();
  final home = kernelHome();
  if (executable == null || home == null) return null;
  return KernelSupervisor(
    executable: executable,
    home: home,
    environment: () async => {...await keys.load(), ...await tools.environment()},
  );
}

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  final modelKeys = ModelKeyStore(SystemSecretStore());
  final localTools = LocalTools(SystemSecretStore());
  final state = AppState(
    store: HostStore(SystemSecretStore()),
    prefs: SystemSecretStore(),
    notifier: LocalNotifier(),
    scanner: platformQrScanner(),
    kernel: _kernel(modelKeys, localTools),
    modelKeys: modelKeys,
    localTools: localTools,
    lockPush: switch (platformPushChannel()) {
      final channel? => LockPush(channel: channel, relay: Uri.parse(pushRelay), store: SystemSecretStore()),
      null => null,
    },
  );
  // 安卓的状态栏、导航栏和 iOS 一样透明（lib/src/ui/shell/system_bars.dart）。
  unawaited(enableEdgeToEdge());
  final window = isDesktop ? SystemWindow() : null;
  final app = IpApp(state: state);
  runApp(
    kPersonal && Platform.isWindows && window != null
        ? ValueListenableBuilder<bool>(
            valueListenable: window.visible,
            builder: (_, visible, child) => TickerMode(enabled: visible, child: child!),
            child: app,
          )
        : app,
  );
  // 上次选的界面语言（设置“外观”里换），读到以后界面跟着换。
  unawaited(loadLanguage(SystemSecretStore()));
  // 上次选的主题皮肤（lib/src/ui/skin/）。
  unawaited(loadSkin(SystemSecretStore()));
  state.init();
  // 桌面：关窗口留在托盘、托盘显示待办数、开机启动（F-17）。
  if (window != null) {
    unawaited(
      DesktopShell(
        state: state,
        tray: SystemTray(),
        window: window,
        autostart: platformAutoStart(),
      ).init().catchError((Object e) => debugPrint('托盘用不了：$e')),
    );
  }
}

class IpApp extends StatefulWidget {
  const IpApp({super.key, required this.state});

  final AppState state;

  @override
  State<IpApp> createState() => _IpAppState();
}

class _IpAppState extends State<IpApp> {
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
    // 手机从后台回来时连接多半已经断了，不等退避马上重连。
    // 前台是 resumed：桌面上窗口失去焦点是 inactive，这时和网页控制台一样算不在前台，来了通知要弹。
    _lifecycle = AppLifecycleListener(
      onResume: widget.state.resumed,
      onStateChange: (s) => widget.state.setForeground(s == AppLifecycleState.resumed),
    );
    appLanguage.addListener(_languageChanged);
    // 换了主题皮肤也整棵树重建：小兵、玻璃窗这些直接读皮肤的地方跟着换。
    appSkin.addListener(_languageChanged);
  }

  /// 换了界面语言：tr() 不经 BuildContext，所以整棵树标脏重建一遍，打开着的面板不关。
  void _languageChanged() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) rebuildAll(context);
    });
  }

  @override
  void dispose() {
    appLanguage.removeListener(_languageChanged);
    appSkin.removeListener(_languageChanged);
    _lifecycle.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AppScope(
      state: widget.state,
      // 设计重构第一步：照 dusk bot 的浅色和深色（lib/src/ui/shell/tokens.dart）。设置里能选跟随系统、浅色、深色。
      // 界面语言（lib/src/l10n/）：设置“外观”里能选中文、English。
      child: ListenableBuilder(
        listenable: Listenable.merge([themeChoice, appLanguage, appSkin]),
        builder: (context, _) => MaterialApp(
          title: appName,
          debugShowCheckedModeBanner: false,
          theme: shellTheme(Brightness.light),
          darkTheme: shellTheme(Brightness.dark),
          themeMode: themeChoice.value,
          locale: appLanguage.value.locale,
          supportedLocales: [for (final l in AppLanguage.values) l.locale],
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          builder: (context, child) =>
              SystemBars(brightness: Theme.of(context).brightness, child: child ?? const SizedBox.shrink()),
          home: const _Root(),
        ),
      ),
    );
  }
}

class _Root extends StatefulWidget {
  const _Root();

  @override
  State<_Root> createState() => _RootState();
}

class _RootState extends State<_Root> {
  bool _hadHost = false;

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    if (!state.ready) return const Scaffold();
    final hasHost = state.host != null;
    // 忘掉主机（“我”页、顶上的“重新配对”）时，推进去的页面（“我”、对话、报告）一起关掉，回到“连接主机”。
    if (_hadHost && !hasHost) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) Navigator.of(context).popUntil((r) => r.isFirst);
      });
    }
    _hadHost = hasHost;
    // 引导的第 2 步内核已经在起了；起不来就先看原因，修好了再回来。
    if (state.onboarding == OnboardingStep.model ||
        (state.onboarding != null && state.kernel!.state != KernelState.failed)) {
      return const OnboardingPage();
    }
    if (!hasHost) return state.localMode ? const LocalPage() : const ConnectPage();
    // 换了主机时主界面整个重建，不带着上一台主机的页面状态。本机内核重启后端口会变，不算换主机。
    return HomePage(key: state.localMode ? const ValueKey('local') : ValueKey(state.host!.address));
  }
}
