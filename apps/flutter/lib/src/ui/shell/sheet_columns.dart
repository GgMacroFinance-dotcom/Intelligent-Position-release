// 三栏浮空窗在手机竖屏上的排布（F-28 ②）：桌面上左、中、右三栏并排；
// 手机上只留中间一栏，左栏变成从左边拉出的抽屉，右栏（员工详情、高级）从底下升起。
// 中间栏的顶栏放 [SheetMenuButton]，手机上它打开抽屉，桌面上不占位。

import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import '../../l10n/l10n.dart';
import 'agent_sheet.dart';
import 'tokens.dart';

/// 分层返回登记：手机侧滑返回或按返回键（及桌面 Esc）时，按优先级从高到低依次剥离最上层打开的抽屉、详情或子视图，
/// 避免单路由里多处内层状态直接把整个 App 退回桌面。
class ShellBackRegistry {
  final _entries = <_ShellBackEntry>[];

  void _add(_ShellBackEntry entry) => _entries.add(entry);
  void _remove(_ShellBackEntry entry) => _entries.remove(entry);

  /// 触发当前激活、优先级最高的一层返回；有处理返回 true。
  bool popTop() {
    _ShellBackEntry? best;
    for (final e in _entries) {
      if (!e.enabled) continue;
      if (best == null || e.priority >= best.priority) best = e;
    }
    if (best == null) return false;
    best.onBack();
    return true;
  }
}

class _ShellBackEntry {
  _ShellBackEntry({required this.priority, required this.enabled, required this.onBack});
  int priority;
  bool enabled;
  VoidCallback onBack;
}

class ShellBackScope extends InheritedWidget {
  const ShellBackScope({super.key, required this.registry, required super.child});

  final ShellBackRegistry registry;

  static ShellBackRegistry? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<ShellBackScope>()?.registry;

  @override
  bool updateShouldNotify(ShellBackScope old) => old.registry != registry;
}

/// 在树上声明一层可被返回键收起的内层视图（如左抽屉、底部详情、对话正文）。
class ShellBackStep extends StatefulWidget {
  const ShellBackStep({
    super.key,
    required this.enabled,
    required this.priority,
    required this.onBack,
    required this.child,
  });

  final bool enabled;
  final int priority;
  final VoidCallback onBack;
  final Widget child;

  @override
  State<ShellBackStep> createState() => _ShellBackStepState();
}

class _ShellBackStepState extends State<ShellBackStep> {
  ShellBackRegistry? _registry;
  late final _entry = _ShellBackEntry(priority: widget.priority, enabled: widget.enabled, onBack: widget.onBack);

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final next = ShellBackScope.maybeOf(context);
    if (!identical(next, _registry)) {
      _registry?._remove(_entry);
      _registry = next;
      _registry?._add(_entry);
    }
  }

  @override
  void didUpdateWidget(ShellBackStep old) {
    super.didUpdateWidget(old);
    _entry
      ..priority = widget.priority
      ..enabled = widget.enabled
      ..onBack = widget.onBack;
  }

  @override
  void dispose() {
    _registry?._remove(_entry);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// 中间栏的顶栏用它找到抽屉。
class SheetColumnsScope extends InheritedWidget {
  const SheetColumnsScope({super.key, required this.compact, required this.openDrawer, required super.child});

  final bool compact;
  final VoidCallback openDrawer;

  static SheetColumnsScope? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<SheetColumnsScope>();

  @override
  bool updateShouldNotify(SheetColumnsScope old) => old.compact != compact;
}

/// 手机上中间栏顶栏最左边的“☰”：打开左栏抽屉。桌面上什么都不画。
class SheetMenuButton extends StatelessWidget {
  const SheetMenuButton({super.key});

  @override
  Widget build(BuildContext context) {
    final scope = SheetColumnsScope.maybeOf(context);
    if (scope == null || !scope.compact) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.only(right: 6),
      child: GlassIconButton(
        key: const ValueKey('sheet-menu'),
        icon: Icons.menu_rounded,
        tooltip: tr('打开左栏'),
        onPressed: scope.openDrawer,
      ),
    );
  }
}

class SheetColumns extends StatefulWidget {
  const SheetColumns({
    super.key,
    required this.sidebar,
    required this.sidebarWidth,
    required this.center,
    this.detail,
    this.detailWidth = 296,
    this.detailOpen = false,
    this.onToggleDetail,
  });

  /// 左栏（桌面固定宽度；手机是抽屉）。
  final Widget sidebar;
  final double sidebarWidth;

  /// 中间栏：调用方按桌面的样子包好（GlassSurface 和边距）；手机上左边补一个内缩。
  final Widget center;

  /// 右栏：[detailOpen] 时显示；手机上从底下升起，点外面或往下拉收起（调 [onToggleDetail]）。
  final Widget? detail;
  final double detailWidth;
  final bool detailOpen;
  final VoidCallback? onToggleDetail;

  /// 手机竖屏：比 [Sizes.compactMax] 窄。
  static bool isCompact(BuildContext context) => MediaQuery.sizeOf(context).width < Sizes.compactMax;

  @override
  State<SheetColumns> createState() => _SheetColumnsState();
}

class _SheetColumnsState extends State<SheetColumns> {
  bool _drawer = false;
  Offset? _downAt;

  void _openDrawer() => setState(() => _drawer = true);
  void _closeDrawer() => setState(() => _drawer = false);

  @override
  Widget build(BuildContext context) {
    final compact = SheetColumns.isCompact(context);
    final showDetail = widget.detailOpen && widget.detail != null;
    if (!compact) {
      return SheetColumnsScope(
        compact: false,
        openDrawer: _openDrawer,
        child: LayoutBuilder(
          builder: (context, box) {
            final overlayDetail = box.maxWidth < 860.0;
            if (!overlayDetail) {
              return Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  SizedBox(width: widget.sidebarWidth, child: widget.sidebar),
                  Expanded(child: widget.center),
                  if (showDetail) SizedBox(width: widget.detailWidth, child: widget.detail),
                ],
              );
            }
            // 手机横屏 / 较窄宽窗（< 860px）：常驻桌面「左栏 + 中主区」双栏；
            // 打开右详情时改为右侧滑出浮层（不把聊天区压窄），点遮罩或返回键收起。
            final sideW = math.min(widget.sidebarWidth, math.max(216.0, box.maxWidth * 0.34));
            final detailW = math.min(widget.detailWidth, box.maxWidth * 0.56).toDouble();
            return ShellBackStep(
              enabled: showDetail && widget.onToggleDetail != null,
              priority: 20,
              onBack: () => widget.onToggleDetail?.call(),
              child: Stack(
                children: [
                  Positioned.fill(
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        SizedBox(width: sideW, child: widget.sidebar),
                        Expanded(child: widget.center),
                      ],
                    ),
                  ),
                  if (showDetail)
                    Positioned.fill(
                      child: GestureDetector(
                        key: const ValueKey('sheet-detail-scrim'),
                        behavior: HitTestBehavior.opaque,
                        onTap: widget.onToggleDetail,
                        child: const ColoredBox(color: Color(0x290E183A)),
                      ),
                    ),
                  if (widget.detail != null)
                    AnimatedPositioned(
                      duration: Motion.dialog,
                      curve: Motion.curve,
                      top: 0,
                      bottom: 0,
                      width: detailW,
                      right: showDetail ? 0 : -detailW - 12,
                      child: _Pane(
                        key: const ValueKey('sheet-detail'),
                        radius: const BorderRadius.horizontal(left: Radius.circular(FrostedSheet.innerRadius)),
                        child: showDetail ? widget.detail! : ExcludeFocus(child: widget.detail!),
                      ),
                    ),
                ],
              ),
            );
          },
        ),
      );
    }

    return ShellBackStep(
      enabled: _drawer,
      priority: 30,
      onBack: _closeDrawer,
      child: ShellBackStep(
        enabled: showDetail && widget.onToggleDetail != null,
        priority: 20,
        onBack: () => widget.onToggleDetail?.call(),
        child: SheetColumnsScope(
          compact: true,
          openDrawer: _openDrawer,
          child: LayoutBuilder(
            builder: (context, box) {
              final drawerW = (widget.sidebarWidth + 24).clamp(0.0, box.maxWidth * 0.86).toDouble();
              final detailH = box.maxHeight * 0.78;
              return Stack(
                children: [
                  Positioned.fill(
                    child: Padding(
                      padding: const EdgeInsets.only(left: FrostedSheet.innerInset),
                      child: widget.center,
                    ),
                  ),
                  // 抽屉和底部详情的遮罩：点一下收起。
                  if (_drawer || showDetail)
                    Positioned.fill(
                      child: GestureDetector(
                        key: const ValueKey('sheet-scrim'),
                        behavior: HitTestBehavior.opaque,
                        onTap: _drawer ? _closeDrawer : widget.onToggleDetail,
                        child: const ColoredBox(color: Color(0x290E183A)),
                      ),
                    ),
                  AnimatedPositioned(
                    duration: Motion.dialog,
                    curve: Motion.curve,
                    left: _drawer ? 0 : -drawerW - 12,
                    top: 0,
                    bottom: 0,
                    width: drawerW,
                    child: _Pane(
                      key: const ValueKey('sheet-drawer'),
                      radius: const BorderRadius.horizontal(right: Radius.circular(FrostedSheet.innerRadius)),
                      // 抽屉里点了一下（换员工、换入口、开对话）就顺手收起；滑动列表不收，
                      // 包在 [KeepDrawerOpen] 里的（重要度滑块等）也不收。
                      child: Listener(
                        behavior: HitTestBehavior.translucent,
                        onPointerDown: (e) => _downAt = e.position,
                        onPointerUp: (e) {
                          final keep = KeepDrawerOpen._pressed;
                          KeepDrawerOpen._pressed = false;
                          final down = _downAt;
                          _downAt = null;
                          if (keep || down == null || (e.position - down).distance > 12) return;
                          WidgetsBinding.instance.addPostFrameCallback((_) {
                            if (mounted && _drawer) _closeDrawer();
                          });
                        },
                        child: _drawer ? widget.sidebar : ExcludeFocus(child: widget.sidebar),
                      ),
                    ),
                  ),
                  AnimatedPositioned(
                    duration: Motion.dialog,
                    curve: Motion.curve,
                    left: 0,
                    right: 0,
                    height: detailH,
                    bottom: showDetail ? 0 : -detailH - 12,
                    child: _Pane(
                      key: const ValueKey('sheet-detail'),
                      radius: const BorderRadius.vertical(top: Radius.circular(FrostedSheet.innerRadius)),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          // 拉手：往下拉或点一下收起。
                          GestureDetector(
                            behavior: HitTestBehavior.opaque,
                            onTap: widget.onToggleDetail,
                            onVerticalDragEnd: (d) {
                              if ((d.primaryVelocity ?? 0) > 200) widget.onToggleDetail?.call();
                            },
                            child: SizedBox(
                              height: 18,
                              child: Center(
                                child: Container(
                                  width: 36,
                                  height: 4,
                                  decoration: BoxDecoration(
                                    color: const Color(0x401A1715),
                                    borderRadius: BorderRadius.circular(2),
                                  ),
                                ),
                              ),
                            ),
                          ),
                          if (widget.detail != null) Expanded(child: widget.detail!),
                        ],
                      ),
                    ),
                  ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }
}

/// 抽屉里点了它包着的东西不收起抽屉（比如重要度的加减和滑块）。
class KeepDrawerOpen extends StatelessWidget {
  const KeepDrawerOpen({super.key, required this.child});

  final Widget child;

  /// 里层先收到按下：记一笔，外层抬起时看到就不收。
  static bool _pressed = false;

  @override
  Widget build(BuildContext context) =>
      Listener(behavior: HitTestBehavior.translucent, onPointerDown: (_) => _pressed = true, child: child);
}

/// 抽屉和底部详情的玻璃底：比外层窗再白一点，盖在中间栏上面看得清。
class _Pane extends StatelessWidget {
  const _Pane({super.key, required this.radius, required this.child});

  final BorderRadius radius;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: radius,
        boxShadow: const [BoxShadow(color: Color(0x2E081230), blurRadius: 24, offset: Offset(0, 6))],
      ),
      child: ClipRRect(
        borderRadius: radius,
        child: BackdropFilter(
          filter: ui.ImageFilter.blur(sigmaX: 24, sigmaY: 24),
          child: ColoredBox(color: const Color(0xE6F4F8FE), child: child),
        ),
      ),
    );
  }
}
