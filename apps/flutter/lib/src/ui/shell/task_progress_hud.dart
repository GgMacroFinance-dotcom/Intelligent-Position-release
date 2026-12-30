// 左上角待办右侧单排清透白 Liquid Glass 细长进度轨、悬停微卡与天穹星球悬停多任务 ETA 卡。
//
// 设计定稿（2026-11-28，形态 2 + 质感 A + 零折叠等比微缩 + 纯英文轻柔时间标注）：
//   - 无外层大白框、无底排彩色例行小棍：整条是一根连续的 Apple Liquid Glass 清透白细长圆角胶囊轨；
//   - 正在跑的全部真实微缩 [CelestialBody]（组长行星）与 [StoneCharm]（执行小兵）全部骑在细轨上（绝不折叠 `+3`），
//     沿 0% -> 100% 各自实时进度排布，纵向明显大过细条；多任务或窄屏时整条与天体平滑等比微缩并做防重叠微调；
//   - 最右端配与天穹星球名同系的轻柔英文预期时间（如 `~14 min left`）；
//   - 悬停任意骑轨星球/小兵 -> 原地正下方浮出 Apple Liquid Glass 详情卡（左锚定防越界压住待办）；
//   - 点击顶部条展开的具体面板内容按用户要求暂不预填，仅保留 [TopTaskProgressHud.onTap] 钩子待后续填充。

import '../../l10n/l10n.dart';

import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/material.dart';

import '../../star_map.dart';
import '../skin/skin.dart';
import 'celestial_body.dart';
import 'run_controls.dart' show pausedLabelColor;
import 'stone_charm.dart';
import 'sub_agent.dart';
import 'task_progress.dart';
import 'tokens.dart';

const _liquidSaturate = <double>[
  1.551, -0.501, -0.050, 0, 0, //
  -0.149, 1.199, -0.050, 0, 0,
  -0.149, -0.501, 1.650, 0, 0,
  0, 0, 0, 1, 0,
];

const _ink = Color(0xFF14171F);
const _ink2 = Color(0x9414171F);
const _ink3 = Color(0x7014171F);
const _hairline = Color(0x1814171F);

void _noopTap() {}

/// 真实微缩执行者徽章：
/// - 组长行星 -> 真实 GPU 着色器 [CelestialBody] 等比微缩（与下方公转星球同一形态、同一相位种子、共享时钟）；
/// - 执行小兵 -> 真实 3D 石雕浮雕 [StoneCharm] 等比微缩（白石/鎏金 + 4 种萌态原样呈现）。
class MiniaturizedActorBadge extends StatelessWidget {
  const MiniaturizedActorBadge({
    super.key,
    required this.celestial,
    this.size = 21.0,
    this.seed = 0.0,
    this.highlighted = false,
    this.blocked = false,
    this.frozen = false,
    this.clock,
    this.subAgentCharm,
    this.subAgentTone = StoneCharmTone.stone,
    this.subAgentStatus = SubAgentStatus.running,
    this.subAgentEphemeral = false,
  });

  final CelestialStyle celestial;
  final double size;
  final double seed;
  final bool highlighted;
  final bool blocked;
  final bool frozen;
  final ValueListenable<double>? clock;

  final StoneCharmStyle? subAgentCharm;
  final StoneCharmTone subAgentTone;
  final SubAgentStatus subAgentStatus;
  final bool subAgentEphemeral;

  static const _bakeRadius = 24.0;

  @override
  Widget build(BuildContext context) {
    if (subAgentCharm case final charm?) {
      return SizedBox.square(
        dimension: size,
        child: Stack(
          clipBehavior: Clip.none,
          alignment: Alignment.center,
          children: [
            Container(
              width: size * 0.72,
              height: size * 0.72,
              decoration: BoxDecoration(
                shape: BoxShape.circle,
                boxShadow: [
                  BoxShadow(
                    color: blocked
                        ? const Color(0x88FF5F57)
                        : highlighted
                        ? const Color(0xB8FFFFFF)
                        : const Color(0x380E183A),
                    blurRadius: highlighted ? 7 : 5,
                    offset: const Offset(0, 1.5),
                  ),
                ],
              ),
            ),
            StoneCharm(
              style: charm,
              tone: subAgentTone,
              size: size,
              status: blocked ? SubAgentStatus.failed : subAgentStatus,
              ephemeral: subAgentEphemeral,
              highlighted: highlighted,
              seed: seed,
            ),
          ],
        ),
      );
    }

    final opticalFactor = switch (celestial) {
      CelestialStyle.ringed => 0.84,
      CelestialStyle.star => 0.88,
      CelestialStyle.ice => 0.92,
      _ => 1.0,
    };
    final targetRadius = size * 0.50 * opticalFactor;
    final scale = (targetRadius / _bakeRadius).clamp(0.20, 1.15);
    final extent = CelestialBody.extentFor(_bakeRadius, celestial);

    return SizedBox.square(
      dimension: size,
      child: Stack(
        clipBehavior: Clip.none,
        alignment: Alignment.center,
        children: [
          if (blocked)
            Container(
              width: size + 2,
              height: size + 2,
              decoration: const BoxDecoration(
                shape: BoxShape.circle,
                boxShadow: [BoxShadow(color: Color(0x99FF5F57), blurRadius: 6, spreadRadius: 0.6)],
              ),
            ),
          OverflowBox(
            maxWidth: extent,
            maxHeight: extent,
            child: Transform.scale(
              scale: scale,
              child: IgnorePointer(
                child: CelestialBody(
                  radius: _bakeRadius,
                  style: celestial,
                  seed: seed,
                  selected: highlighted,
                  frozen: frozen,
                  clock: clock,
                  onTap: _noopTap,
                  semanticsLabel: celestial.bodyName,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// 形态 2 + 质感 A：单排清透白 Apple Liquid Glass 细长进度胶囊 + 骑轨真实微缩星球/石雕小兵（零折叠，等比缩放）。
class TopTaskProgressHud extends StatefulWidget {
  const TopTaskProgressHud({
    super.key,
    required this.snapshot,
    required this.maxBarWidth,
    this.clock,
    this.frozen = false,
    this.suppressHover = false,
    this.onTap,
    this.onPullDown,
  });

  final TaskProgressSnapshot snapshot;
  final double maxBarWidth;
  final ValueListenable<double>? clock;
  final bool frozen;

  /// 当正在拖拽星球时，抑制悬停微卡避免视觉打架。
  final bool suppressHover;

  /// 点击顶部进度条原地展开等宽「小组进程」下拉卷帘。
  final VoidCallback? onTap;

  /// 向下拖拽顶部进度条时的拉帘展开回调（默认回落到 [onTap]）。
  final VoidCallback? onPullDown;

  @override
  State<TopTaskProgressHud> createState() => _TopTaskProgressHudState();
}

class _TopTaskProgressHudState extends State<TopTaskProgressHud> {
  String? _hoveredTaskId;
  bool _barHovered = false;
  Timer? _clearTimer;
  double _pullDownAccum = 0.0;
  bool _pullTriggered = false;

  static const _baseActorSize = 22.0;
  static const _baseRailHeight = 8.5;

  @override
  void dispose() {
    _clearTimer?.cancel();
    super.dispose();
  }

  void _hoverTask(String id) {
    _clearTimer?.cancel();
    if (_hoveredTaskId == id && _barHovered) return;
    setState(() {
      _hoveredTaskId = id;
      _barHovered = true;
    });
  }

  void _scheduleClear() {
    _clearTimer?.cancel();
    _clearTimer = Timer(const Duration(milliseconds: 140), () {
      if (!mounted) return;
      setState(() {
        _hoveredTaskId = null;
        _barHovered = false;
      });
    });
  }

  /// 按当前并发数与可用宽度计算统一等比缩放系数：绝不折叠 `+N`，人多或窄屏时整条与天体同步优雅微缩。
  double _computeScale(double railWidth, int count) {
    final widthScale = (railWidth / 300.0).clamp(0.72, 1.0);
    if (count <= 1) return widthScale;
    final densityScale = ((railWidth - 14.0) / (count * 26.0)).clamp(0.64, 1.0);
    return math.min(widthScale, densityScale).clamp(0.64, 1.0);
  }

  /// 把各任务的真实进度（0% -> 100%）映射为细轨上的 X 中心坐标，并做一维最小间距防重叠松弛，保证每颗天体都清晰可悬停。
  List<double> _resolveMarkerXs({
    required List<TaskProgressItem> ordered,
    required double railWidth,
    required double actorSize,
  }) {
    final n = ordered.length;
    if (n == 0) return const [];
    final pad = actorSize * 0.54;
    final span = math.max(1.0, railWidth - pad * 2);
    if (n == 1) {
      return [pad + ordered.first.progress.clamp(0.05, 0.96) * span];
    }

    final targets = [for (final item in ordered) pad + item.progress.clamp(0.04, 0.96) * span];
    final minGap = math.min(actorSize * 0.98, span / (n - 1));
    final xs = List<double>.of(targets);

    // 前向推开：保证相邻天体至少留出 minGap。
    for (var i = 1; i < n; i++) {
      if (xs[i] < xs[i - 1] + minGap) {
        xs[i] = xs[i - 1] + minGap;
      }
    }
    // 右边界回拉：绝不越出细轨右端。
    final maxX = railWidth - pad;
    if (xs[n - 1] > maxX) {
      xs[n - 1] = maxX;
      for (var i = n - 2; i >= 0; i--) {
        if (xs[i] > xs[i + 1] - minGap) {
          xs[i] = xs[i + 1] - minGap;
        }
      }
    }
    // 左边界兜底夹紧。
    if (xs[0] < pad) {
      xs[0] = pad;
      for (var i = 1; i < n; i++) {
        if (xs[i] < xs[i - 1] + minGap) {
          xs[i] = xs[i - 1] + minGap;
        }
      }
    }
    return xs;
  }

  @override
  Widget build(BuildContext context) {
    final snap = widget.snapshot;
    final active = snap.activeRuns;
    final newestId = active.isNotEmpty ? active.first.id : null;
    final railWidth = widget.maxBarWidth.clamp(140.0, 720.0);
    final scale = _computeScale(railWidth, active.length);
    final actorSize = _baseActorSize * scale;
    final railHeight = _baseRailHeight * scale;
    final rowHeight = _baseActorSize;

    // 沿 0% -> 100% 轨道从左到右排列：刚派发进度低者在左，接近完成者在右；同进度时较新的排更左。
    final ordered = List<TaskProgressItem>.of(active)
      ..sort((a, b) {
        final p = a.progress.compareTo(b.progress);
        if (p != 0) return p;
        return b.createdAtMs.compareTo(a.createdAtMs);
      });
    final markerXs = _resolveMarkerXs(ordered: ordered, railWidth: railWidth, actorSize: actorSize);

    TaskProgressItem? hoveredTask;
    double hoveredMarkerX = 0.0;
    if (_hoveredTaskId != null) {
      for (var i = 0; i < ordered.length; i++) {
        if (ordered[i].id == _hoveredTaskId) {
          hoveredTask = ordered[i];
          hoveredMarkerX = markerXs[i];
          break;
        }
      }
    }

    final showPopover = !widget.suppressHover && hoveredTask != null;
    final leadProgress = ordered.isEmpty ? 0.0 : ordered.map((e) => e.progress).reduce(math.max).clamp(0.06, 1.0);
    final allBlocked = active.isNotEmpty && snap.maxRemainingMinutes == null && snap.blockedCount > 0;
    final popoverOffsetX = (hoveredMarkerX - 134.0).clamp(0.0, math.max(0.0, railWidth - 268.0)).toDouble();

    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        MouseRegion(
          cursor: widget.onTap != null ? SystemMouseCursors.click : MouseCursor.defer,
          onEnter: (_) {
            _clearTimer?.cancel();
            if (!_barHovered) setState(() => _barHovered = true);
          },
          onExit: (_) => _scheduleClear(),
          child: GestureDetector(
            key: const ValueKey('top-task-hud-trigger'),
            behavior: HitTestBehavior.translucent,
            onTap: widget.onTap,
            onVerticalDragStart: (widget.onPullDown ?? widget.onTap) != null
                ? (_) {
                    _pullDownAccum = 0.0;
                    _pullTriggered = false;
                  }
                : null,
            onVerticalDragUpdate: (widget.onPullDown ?? widget.onTap) != null
                ? (d) {
                    if (_pullTriggered) return;
                    _pullDownAccum = (_pullDownAccum + d.delta.dy).clamp(0.0, 200.0);
                    if (_pullDownAccum >= 16.0) {
                      _pullTriggered = true;
                      (widget.onPullDown ?? widget.onTap)?.call();
                    }
                  }
                : null,
            onVerticalDragEnd: (widget.onPullDown ?? widget.onTap) != null
                ? (d) {
                    if (!_pullTriggered && d.velocity.pixelsPerSecond.dy > 180.0) {
                      _pullTriggered = true;
                      (widget.onPullDown ?? widget.onTap)?.call();
                    }
                    _pullDownAccum = 0.0;
                  }
                : null,
            child: SizedBox(
              height: rowHeight,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.center,
                children: [
                  SizedBox(
                    width: railWidth,
                    height: rowHeight,
                    child: _ContinuousGlassTrack(
                      ordered: ordered,
                      markerXs: markerXs,
                      railHeight: railHeight,
                      rowHeight: rowHeight,
                      actorSize: actorSize,
                      leadProgress: leadProgress,
                      allBlocked: allBlocked,
                      hasPaused: snap.paused.isNotEmpty,
                      hoveredId: _hoveredTaskId,
                      barHovered: _barHovered,
                      clock: widget.clock,
                      frozen: widget.frozen,
                      onHoverRun: _hoverTask,
                    ),
                  ),
                  SizedBox(width: 10.0 * (0.85 + 0.15 * scale)),
                  ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 110),
                    child: FittedBox(
                      fit: BoxFit.scaleDown,
                      child: _SkyEnglishStatus(
                        key: const ValueKey('top-task-hud-eta'),
                        activeCount: active.length - snap.blockedCount,
                        blockedCount: snap.blockedCount,
                        fallbackText: snap.topSummaryEta,
                        pausedCount: snap.paused.length,
                        scale: scale,
                        hovered: _barHovered,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
        if (showPopover)
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: IgnorePointer(
              child: AnimatedContainer(
                duration: const Duration(milliseconds: 160),
                curve: Motion.curve,
                transform: Matrix4.translationValues(popoverOffsetX, 0, 0),
                child: _HudTaskHoverCard(
                  key: ValueKey('hud-hover-task-${hoveredTask.id}'),
                  item: hoveredTask,
                  isNewest: newestId == hoveredTask.id,
                  clock: widget.clock,
                  frozen: widget.frozen,
                ),
              ),
            ),
          ),
      ],
    );
  }
}

/// 单根连续 Apple Liquid Glass 细长胶囊轨 + 全员骑轨微缩天体（无折叠、无深黑底、无荧光色）。
class _ContinuousGlassTrack extends StatelessWidget {
  const _ContinuousGlassTrack({
    required this.ordered,
    required this.markerXs,
    required this.railHeight,
    required this.rowHeight,
    required this.actorSize,
    required this.leadProgress,
    required this.allBlocked,
    required this.hasPaused,
    required this.hoveredId,
    required this.barHovered,
    required this.clock,
    required this.frozen,
    required this.onHoverRun,
  });

  final List<TaskProgressItem> ordered;
  final List<double> markerXs;
  final double railHeight;
  final double rowHeight;
  final double actorSize;
  final double leadProgress;
  final bool allBlocked;
  final bool hasPaused;
  final String? hoveredId;
  final bool barHovered;
  final ValueListenable<double>? clock;
  final bool frozen;
  final ValueChanged<String> onHoverRun;

  @override
  Widget build(BuildContext context) {
    final radius = BorderRadius.circular(railHeight / 2);
    final railTop = (rowHeight - railHeight) / 2;

    final fillGradient = allBlocked
        ? const LinearGradient(colors: [Color(0x9EFF948E), Color(0xDBFF5F57)])
        : const LinearGradient(colors: [Color(0xA8FFFFFF), Color(0xDEFFFDF6), Color(0xFAFFF2C9)]);

    // 悬停的那颗天体放到 Stack 最顶层，避免放大时被相邻天体压住。
    final paintOrder = <int>[
      for (var i = 0; i < ordered.length; i++)
        if (ordered[i].id != hoveredId) i,
      for (var i = 0; i < ordered.length; i++)
        if (ordered[i].id == hoveredId) i,
    ];

    return Stack(
      clipBehavior: Clip.none,
      alignment: Alignment.centerLeft,
      children: [
        // 1. 质感 A：单根连续清透白 Liquid Glass 细长胶囊轨（模糊增饱和 + 半透乳白受光渐变 + 镜面细边）。
        Positioned(
          left: 0,
          right: 0,
          top: railTop,
          height: railHeight,
          child: DecoratedBox(
            decoration: BoxDecoration(
              borderRadius: radius,
              boxShadow: [
                BoxShadow(
                  color: barHovered ? const Color(0x3D0E183A) : const Color(0x2B0E183A),
                  offset: const Offset(0, 6),
                  blurRadius: 16,
                  spreadRadius: -4,
                ),
                const BoxShadow(color: Color(0x160E183A), offset: Offset(0, 1.5), blurRadius: 4),
              ],
            ),
            child: ClipRRect(
              borderRadius: radius,
              child: BackdropFilter(
                filter: compactGlassFilter(
                  context,
                  sigma: 20,
                  saturation: const ui.ColorFilter.matrix(_liquidSaturate),
                ),
                child: AnimatedContainer(
                  duration: const Duration(milliseconds: 180),
                  curve: Motion.curve,
                  decoration: BoxDecoration(
                    borderRadius: radius,
                    gradient: LinearGradient(
                      begin: Alignment.topLeft,
                      end: Alignment.bottomRight,
                      colors: barHovered
                          ? const [Color(0x88FFFFFF), Color(0x5EFAF7F2), Color(0x70F6F2EA)]
                          : const [Color(0x6EFFFFFF), Color(0x4AFAF7F2), Color(0x5CF6F2EA)],
                    ),
                    border: Border.all(
                      color: barHovered ? const Color(0xD4FFFFFF) : const Color(0x99FFFFFF),
                      width: 0.75,
                    ),
                  ),
                  child: ordered.isEmpty
                      ? const SizedBox.shrink()
                      : Padding(
                          padding: const EdgeInsets.all(1.0),
                          child: Align(
                            alignment: Alignment.centerLeft,
                            child: AnimatedFractionallySizedBox(
                              duration: const Duration(milliseconds: 260),
                              curve: Motion.curve,
                              widthFactor: leadProgress,
                              heightFactor: 1.0,
                              child: DecoratedBox(
                                decoration: BoxDecoration(gradient: fillGradient, borderRadius: radius),
                              ),
                            ),
                          ),
                        ),
                ),
              ),
            ),
          ),
        ),
        // 2. 空闲态：左端安静停一颗微缩星芒，保持液态玻璃细轨的辨识度。
        if (ordered.isEmpty)
          Positioned(
            left: 2,
            top: (rowHeight - actorSize * 0.85) / 2,
            child: hasPaused
                ? Icon(
                    Icons.pause_circle_filled_rounded,
                    key: const ValueKey('top-task-paused'),
                    size: actorSize * 0.85,
                    color: pausedLabelColor,
                  )
                : MiniaturizedActorBadge(
                    celestial: CelestialStyle.star,
                    size: actorSize * 0.85,
                    highlighted: barHovered,
                    frozen: frozen,
                    clock: clock,
                  ),
          ),
        // 3. 活跃态：全部正在执行的组长行星与石雕小兵按进度骑在细轨上，零折叠。
        for (final idx in paintOrder)
          _RidingActorMarker(
            key: ValueKey('top-task-seg-${ordered[idx].id}'),
            item: ordered[idx],
            centerX: markerXs[idx],
            rowHeight: rowHeight,
            actorSize: actorSize,
            highlighted: hoveredId == ordered[idx].id,
            clock: clock,
            frozen: frozen,
            onHover: () => onHoverRun(ordered[idx].id),
          ),
      ],
    );
  }
}

class _RidingActorMarker extends StatelessWidget {
  const _RidingActorMarker({
    super.key,
    required this.item,
    required this.centerX,
    required this.rowHeight,
    required this.actorSize,
    required this.highlighted,
    required this.clock,
    required this.frozen,
    required this.onHover,
  });

  final TaskProgressItem item;
  final double centerX;
  final double rowHeight;
  final double actorSize;
  final bool highlighted;
  final ValueListenable<double>? clock;
  final bool frozen;
  final VoidCallback onHover;

  @override
  Widget build(BuildContext context) {
    final top = (rowHeight - actorSize) / 2;
    return AnimatedPositioned(
      duration: const Duration(milliseconds: 220),
      curve: Motion.curve,
      left: centerX - actorSize / 2,
      top: top,
      width: actorSize,
      height: actorSize,
      child: MouseRegion(
        onEnter: (_) => onHover(),
        child: AnimatedScale(
          duration: const Duration(milliseconds: 150),
          curve: Motion.curve,
          scale: highlighted ? 1.18 : 1.0,
          child: Stack(
            clipBehavior: Clip.none,
            alignment: Alignment.center,
            children: [
              // 固定例行执行中带极柔和淡金光晕；悬停带清透白光环。
              if (highlighted || item.isRoutine)
                Container(
                  width: actorSize + 2,
                  height: actorSize + 2,
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    boxShadow: [
                      BoxShadow(
                        color: highlighted ? const Color(0xB8FFFFFF) : const Color(0x66F5CA68),
                        blurRadius: highlighted ? 8 : 6,
                        spreadRadius: highlighted ? 0.8 : 0.2,
                      ),
                    ],
                  ),
                ),
              MiniaturizedActorBadge(
                key: ValueKey('top-task-actor-${item.id}'),
                celestial: item.celestial,
                size: actorSize,
                seed: item.actorSeed,
                highlighted: highlighted,
                blocked: item.isBlocked,
                frozen: frozen,
                clock: clock,
                subAgentCharm: item.subAgentCharm,
                subAgentTone: item.subAgentTone,
                subAgentStatus: item.subAgentStatus,
                subAgentEphemeral: item.subAgentEphemeral,
              ),
              if (item.isBlocked)
                Positioned(
                  right: -1,
                  bottom: -1,
                  child: Container(
                    width: 6,
                    height: 6,
                    decoration: BoxDecoration(
                      color: const Color(0xFFFF453A),
                      shape: BoxShape.circle,
                      border: Border.all(color: const Color(0xEEFFFFFF), width: 1),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// 细轨右侧极轻柔客观英文状态标注（如 `6 running`、`5 active · 1 blocked`、`next 23:00`、`all clear`），
/// 沿用天穹星球名 _PlanetLabel 同一套柔和暖白字感与漫射影；存在受阻项时仅对 `N blocked` 轻点柔和淡红。
class _SkyEnglishStatus extends StatelessWidget {
  const _SkyEnglishStatus({
    super.key,
    required this.activeCount,
    required this.blockedCount,
    required this.fallbackText,
    required this.pausedCount,
    required this.scale,
    this.hovered = false,
  });

  final int activeCount;
  final int blockedCount;
  final String fallbackText;
  final int pausedCount;
  final double scale;
  final bool hovered;

  @override
  Widget build(BuildContext context) {
    final lightSky = appSkin.value.palette.lightSky;
    final baseStyle = TextStyle(
      fontSize: 11.5 * (0.90 + 0.10 * scale),
      fontWeight: FontWeight.w500,
      color: lightSky
          ? (hovered ? const Color(0xFF3B1830) : const Color(0xD93B1830))
          : (hovered ? const Color(0xFFFFFCF2) : const Color(0xE0FFF9EC)),
      letterSpacing: 0.15,
      height: 1.0,
      fontFeatures: const [FontFeature.tabularFigures()],
      shadows: [
        Shadow(
          color: lightSky ? const Color(0xE6FFFFFF) : const Color(0xA80A1432),
          offset: const Offset(0, 1),
          blurRadius: 8,
        ),
      ],
    );
    final blockedStyle = baseStyle.copyWith(
      color: lightSky ? const Color(0xFFC21E3A) : (hovered ? const Color(0xFFFFDFDC) : const Color(0xF0FFC6C2)),
    );

    if (pausedCount > 0 && (activeCount == 0 || blockedCount == 0)) {
      return Text(fallbackText, style: baseStyle);
    }
    if (activeCount > 0 && blockedCount > 0) {
      return Text.rich(
        TextSpan(
          style: baseStyle,
          children: [
            TextSpan(text: '$activeCount active'),
            TextSpan(
              text: ' · ',
              style: baseStyle.copyWith(color: const Color(0x99FFF9EC)),
            ),
            TextSpan(text: '$blockedCount blocked', style: blockedStyle),
            if (pausedCount > 0) TextSpan(text: '\n$pausedCount paused'),
          ],
        ),
      );
    }

    return Text(fallbackText, style: blockedCount > 0 ? blockedStyle : baseStyle);
  }
}

/// 悬停顶部任务分段时浮出的 Apple Liquid Glass 详情卡。
class _HudTaskHoverCard extends StatelessWidget {
  const _HudTaskHoverCard({
    super.key,
    required this.item,
    required this.isNewest,
    required this.clock,
    required this.frozen,
  });

  final TaskProgressItem item;
  final bool isNewest;
  final ValueListenable<double>? clock;
  final bool frozen;

  @override
  Widget build(BuildContext context) {
    final etaText = item.isBlocked
        ? tr('卡住 {minutes}m', {'minutes': item.blockedMinutes ?? 1})
        : item.etaMinutes != null
        ? tr('剩 {eta}', {'eta': formatEtaShort(item.etaMinutes!)})
        : item.stage.label;
    final etaBg = item.isBlocked
        ? const Color(0x21E0312B)
        : item.isRoutine
        ? const Color(0x26D99B26)
        : const Color(0x1C007AFF);
    final etaFg = item.isBlocked
        ? const Color(0xFFC8251E)
        : item.isRoutine
        ? const Color(0xFF8C5A00)
        : const Color(0xFF0060CC);
    final barColors = item.isBlocked
        ? const [Color(0xFFC92622), Color(0xFFFF635C)]
        : item.isRoutine
        ? const [Color(0xFF1E9E52), Color(0xFF3AD16C)]
        : const [Color(0xFF1B6CE0), Color(0xFF54A6FF)];

    final expectedFinish = item.etaMinutes != null
        ? tr('预计 {time}', {'time': formatClockHm(DateTime.now().millisecondsSinceEpoch + item.etaMinutes! * 60000)})
        : item.isBlocked
        ? tr('需人工介入')
        : tr('执行中');

    return _GlassCardBox(
      width: 268,
      radius: 16,
      padding: const EdgeInsets.fromLTRB(12, 10, 12, 10),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              MiniaturizedActorBadge(
                celestial: item.celestial,
                size: 21,
                seed: item.actorSeed,
                blocked: item.isBlocked,
                frozen: frozen,
                clock: clock,
                subAgentCharm: item.subAgentCharm,
                subAgentTone: item.subAgentTone,
                subAgentStatus: item.subAgentStatus,
                subAgentEphemeral: item.subAgentEphemeral,
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      item.agentName,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: _ink),
                    ),
                    Text(
                      isNewest ? tr('{roleLabel} · 最新任务', {'roleLabel': item.roleLabel}) : item.roleLabel,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontSize: 10, color: _ink3),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 6),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
                decoration: BoxDecoration(color: etaBg, borderRadius: BorderRadius.circular(999)),
                child: Text(
                  etaText,
                  style: TextStyle(
                    fontSize: 10.5,
                    fontWeight: FontWeight.w700,
                    color: etaFg,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: 6),
          Row(
            children: [
              Expanded(
                child: Text(
                  item.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: _ink),
                ),
              ),
              const SizedBox(width: 6),
              _KindTag(kind: item.kind, blocked: item.isBlocked, subAgent: item.isSubAgent),
            ],
          ),
          const SizedBox(height: 3),
          Text(
            tr('{summary}（{percent}%）', {'summary': item.stepSummary, 'percent': item.progressPercent}),
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(fontSize: 10.5, color: _ink2),
          ),
          const SizedBox(height: 7),
          ClipRRect(
            borderRadius: BorderRadius.circular(999),
            child: Container(
              height: 4.5,
              color: const Color(0x1614171F),
              alignment: Alignment.centerLeft,
              child: FractionallySizedBox(
                widthFactor: item.progress.clamp(0.05, 1.0),
                child: DecoratedBox(
                  decoration: BoxDecoration(gradient: LinearGradient(colors: barColors)),
                ),
              ),
            ),
          ),
          const SizedBox(height: 7),
          Container(
            padding: const EdgeInsets.only(top: 6),
            decoration: const BoxDecoration(
              border: Border(top: BorderSide(color: _hairline, width: 0.6)),
            ),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    item.subAgentNotes.isNotEmpty
                        ? item.subAgentNotes.join(' · ')
                        : item.isSubAgent
                        ? tr('隔离执行流 · 独立回报组长')
                        : tr('实时进度同步中'),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(fontSize: 10, color: _ink3),
                  ),
                ),
                const SizedBox(width: 6),
                Text(
                  expectedFinish,
                  style: const TextStyle(
                    fontSize: 10,
                    fontWeight: FontWeight.w600,
                    color: _ink2,
                    fontFeatures: [FontFeature.tabularFigures()],
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// 天穹星球悬停时浮出的多任务并发 ETA 卡（严格 IgnorePointer，绝不抢占星球拖拽或小兵点击事件）。
class PlanetHoverEtaCard extends StatelessWidget {
  const PlanetHoverEtaCard({
    super.key,
    required this.body,
    required this.roleLabel,
    required this.activeRuns,
    this.nextRoutine,
    this.clock,
    this.frozen = false,
  });

  final BotBody body;
  final String roleLabel;
  final List<TaskProgressItem> activeRuns;
  final DailyRoutineItem? nextRoutine;
  final ValueListenable<double>? clock;
  final bool frozen;

  @override
  Widget build(BuildContext context) {
    final style = CelestialStyle.fromCelestial(body.celestial);
    final seed = ((body.agent.id.hashCode & 0x7fffffff) % 997) / 997.0;
    final hasRuns = activeRuns.isNotEmpty;
    final badgeText = body.paused
        ? tr('已暂停')
        : activeRuns.length > 1
        ? tr('{activeRunsCount} 项并发', {'activeRunsCount': activeRuns.length})
        : hasRuns
        ? (activeRuns.first.isBlocked
              ? tr('受阻')
              : activeRuns.first.etaMinutes != null
              ? tr('剩 {eta}', {'eta': formatEtaShort(activeRuns.first.etaMinutes!)})
              : tr('进行中'))
        : (nextRoutine != null ? tr('下班 {time}', {'time': nextRoutine!.timeLabel}) : tr('待命中'));
    final badgeBg = body.paused
        ? const Color(0x18787880)
        : hasRuns && activeRuns.any((r) => r.isBlocked)
        ? const Color(0x21E0312B)
        : hasRuns
        ? const Color(0x1C007AFF)
        : const Color(0x1E1A9E38);
    final badgeFg = body.paused
        ? pausedLabelColor
        : hasRuns && activeRuns.any((r) => r.isBlocked)
        ? const Color(0xFFC8251E)
        : hasRuns
        ? const Color(0xFF0060CC)
        : const Color(0xFF137C2C);

    return IgnorePointer(
      child: _GlassCardBox(
        key: ValueKey('planet-hover-eta-${body.agent.id}'),
        width: 242,
        radius: 15,
        padding: const EdgeInsets.fromLTRB(11, 9, 11, 9),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                MiniaturizedActorBadge(celestial: style, size: 19, seed: seed, frozen: frozen, clock: clock),
                const SizedBox(width: 7),
                Expanded(
                  child: Text(
                    '${body.agent.name} · $roleLabel',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(fontSize: 11.5, fontWeight: FontWeight.w600, color: _ink),
                  ),
                ),
                const SizedBox(width: 5),
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 6.5, vertical: 1.5),
                  decoration: BoxDecoration(color: badgeBg, borderRadius: BorderRadius.circular(999)),
                  child: Text(
                    badgeText,
                    style: TextStyle(
                      fontSize: 9.5,
                      fontWeight: FontWeight.w700,
                      color: badgeFg,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
              ],
            ),
            if (hasRuns) ...[
              const SizedBox(height: 6),
              for (final r in activeRuns.take(3))
                Container(
                  padding: const EdgeInsets.only(top: 5, bottom: 3),
                  decoration: const BoxDecoration(
                    border: Border(top: BorderSide(color: _hairline, width: 0.5)),
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Row(
                        children: [
                          if (r.isSubAgent) ...[
                            MiniaturizedActorBadge(
                              celestial: r.celestial,
                              size: 13,
                              seed: r.actorSeed,
                              subAgentCharm: r.subAgentCharm,
                              subAgentTone: r.subAgentTone,
                              subAgentStatus: r.subAgentStatus,
                              subAgentEphemeral: r.subAgentEphemeral,
                            ),
                            const SizedBox(width: 4),
                          ],
                          Expanded(
                            child: Text(
                              r.isSubAgent ? '${r.agentName} · ${r.title}' : r.title,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: _ink),
                            ),
                          ),
                          const SizedBox(width: 6),
                          Text(
                            r.isBlocked
                                ? tr('卡住 {minutes}m', {'minutes': r.blockedMinutes ?? 1})
                                : r.etaMinutes != null
                                ? tr('剩 {eta}', {'eta': formatEtaShort(r.etaMinutes!)})
                                : '${r.progressPercent}%',
                            style: TextStyle(
                              fontSize: 10,
                              fontWeight: FontWeight.w700,
                              color: r.isBlocked
                                  ? const Color(0xFFC8251E)
                                  : r.isRoutine
                                  ? const Color(0xFF15803D)
                                  : const Color(0xFF0060CC),
                              fontFeatures: const [FontFeature.tabularFigures()],
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 4),
                      ClipRRect(
                        borderRadius: BorderRadius.circular(999),
                        child: Container(
                          height: 3.5,
                          color: const Color(0x1614171F),
                          alignment: Alignment.centerLeft,
                          child: FractionallySizedBox(
                            widthFactor: r.progress.clamp(0.06, 1.0),
                            child: DecoratedBox(
                              decoration: BoxDecoration(
                                color: r.isBlocked
                                    ? const Color(0xFFFF5F57)
                                    : r.isRoutine
                                    ? const Color(0xFF28C840)
                                    : const Color(0xFF007AFF),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
            ] else if (nextRoutine == null && !body.paused) ...[
              const SizedBox(height: 5),
              Text(tr('当前无进行中任务，随时可派活。'), style: TextStyle(fontSize: 10.5, color: _ink3)),
            ],
            if (nextRoutine != null)
              Container(
                margin: const EdgeInsets.only(top: 5),
                padding: const EdgeInsets.only(top: 5),
                decoration: const BoxDecoration(
                  border: Border(top: BorderSide(color: _hairline, width: 0.5)),
                ),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        tr('下一班 {time} · {title}', {'time': nextRoutine!.timeLabel, 'title': nextRoutine!.title}),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(fontSize: 10, color: _ink2),
                      ),
                    ),
                    // 还没有做完过的运行时主机给不出用时，不写。
                    if (nextRoutine!.avgMinutes case final avg?) ...[
                      const SizedBox(width: 6),
                      Text(
                        tr('均耗 ~{minutes}m', {'minutes': avg}),
                        style: const TextStyle(
                          fontSize: 9.5,
                          color: _ink3,
                          fontFeatures: [FontFeature.tabularFigures()],
                        ),
                      ),
                    ],
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }
}

class _KindTag extends StatelessWidget {
  const _KindTag({required this.kind, required this.blocked, this.subAgent = false});

  final TaskTrackKind kind;
  final bool blocked;
  final bool subAgent;

  @override
  Widget build(BuildContext context) {
    final (bg, fg, label) = blocked
        ? (const Color(0x21E0312B), const Color(0xFFC8251E), tr('受阻'))
        : subAgent
        ? (const Color(0x229C6B16), const Color(0xFF7D530C), tr('小兵执行'))
        : kind == TaskTrackKind.routine
        ? (const Color(0x24D99B26), const Color(0xFF8C5A00), tr('固定例行'))
        : (const Color(0x1C007AFF), const Color(0xFF0060CC), tr('临时派发'));
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 5.5, vertical: 1.5),
      decoration: BoxDecoration(color: bg, borderRadius: BorderRadius.circular(5)),
      child: Text(
        label,
        style: TextStyle(fontSize: 9, fontWeight: FontWeight.w700, color: fg),
      ),
    );
  }
}

/// 统一的 Apple Liquid Glass 悬停微卡与展开面板容器（严格同心超椭圆 + 高模糊增饱和 + 镜面边）。
class _GlassCardBox extends StatelessWidget {
  const _GlassCardBox({
    super.key,
    required this.width,
    required this.radius,
    required this.padding,
    required this.child,
  });

  final double width;
  final double radius;
  final EdgeInsetsGeometry padding;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final br = BorderRadius.circular(radius);
    final shape = RoundedSuperellipseBorder(
      borderRadius: br,
      side: const BorderSide(color: Color(0x96FFFFFF), width: 0.75),
    );
    const gradient = LinearGradient(
      begin: Alignment.topLeft,
      end: Alignment.bottomRight,
      colors: [Color(0xD8FFFFFF), Color(0xC2FCFAF7), Color(0xCCF7F4EE)],
      stops: [0.0, 0.56, 1.0],
    );
    return Theme(
      data: _hudGlassTheme,
      child: DecoratedBox(
        decoration: ShapeDecoration(
          shape: RoundedSuperellipseBorder(borderRadius: br),
          shadows: const [
            BoxShadow(color: Color(0x3D0E183A), offset: Offset(0, 16), blurRadius: 38, spreadRadius: -12),
            BoxShadow(color: Color(0x140E183A), offset: Offset(0, 2), blurRadius: 8),
          ],
        ),
        child: ClipRSuperellipse(
          borderRadius: br,
          child: BackdropFilter(
            filter: ui.ImageFilter.compose(
              outer: const ui.ColorFilter.matrix(_liquidSaturate),
              inner: ui.ImageFilter.blur(sigmaX: 30, sigmaY: 30),
            ),
            child: Container(
              width: width,
              decoration: ShapeDecoration(gradient: gradient, shape: shape),
              child: Material(
                type: MaterialType.transparency,
                child: Padding(padding: padding, child: child),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

ThemeData get _hudGlassTheme => glassTheme();

/// 点击或下拉顶部进度条后原地替换展开的「小组进程」清透白 Apple Liquid Glass 下拉卷帘（Swiss Grid 严谨排版）：
///   - 与左侧「待办」共用同一套 `26px` 同心超椭圆玻璃壳、顶缘齐平（`top: 16`）、标题中线齐平（`Y = 36`）；
///   - 严格与顶部进度条等宽、左缘对齐 `hudLeft`，全卡锁定四条瑞士垂直网格线：
///       * 网格线 ①（`X = 16`）：顶栏标题、左列 40px 固定轨（行星弧 / `17:00` 时刻 / `待命` 标签）、主分区线；
///       * 网格线 ②（`X = 68` = 16 + 40 + 12）：全部小组标题、主航迹 `0%`、小兵微轨 `0%`、组间内缩分隔线、日程条目、待命行星起点；
///       * 网格线 ③（`X = W - 54`）：全部主航迹与小兵发丝微轨共享严格一致的 `100%` 终点；
///       * 网格线 ④（`X = W - 16`）：顶栏收起键、全部主任务/小兵/日程剩余时间与百分比统一贴齐同一右墙；
///   - 多行小组严格采用「光学顶对齐」：组长行星与主任务同行基线锁定，无论含 0/1/2 名小兵绝不上下漂移。
class SquadProgressPanel extends StatefulWidget {
  const SquadProgressPanel({
    super.key,
    required this.snapshot,
    required this.activeSquads,
    required this.standbySquads,
    required this.width,
    required this.maxHeight,
    required this.onClose,
    required this.onOpenLead,
    required this.onOpenSubAgent,
    this.clock,
    this.frozen = false,
  });

  final TaskProgressSnapshot snapshot;
  final List<TaskSquadGroup> activeSquads;
  final List<TaskSquadGroup> standbySquads;
  final double width;
  final double maxHeight;
  final VoidCallback onClose;
  final ValueChanged<String> onOpenLead;
  final void Function(String leadAgentId, String subAgentId) onOpenSubAgent;
  final ValueListenable<double>? clock;
  final bool frozen;

  @override
  State<SquadProgressPanel> createState() => _SquadProgressPanelState();
}

class _SquadProgressPanelState extends State<SquadProgressPanel> with SingleTickerProviderStateMixin {
  late final AnimationController _unroll = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 240),
  );
  double _dragUpPx = 0.0;

  // 严格 4pt/8pt 瑞士网格常量：所有分区共用同一套垂直纵轴，0 像素错位。
  // 外圆角 26 - 悬停外边距 12 = 精确 14px 同心内圆角；悬停框内左右各留 10px 呼吸垫 -> 内容墙严格落在 X=22 与 X=W-22。
  static const _outerRadius = 26.0;
  static const _hoverMargin = 12.0;
  static const _rowPaddingH = 10.0;
  static const _outerGutter = _hoverMargin + _rowPaddingH; // 22px
  static const _leadingColW = 40.0; // X=22..62（行星弧 / 日程时刻 / 待命标签）
  static const _leadingGap = 12.0; // X=62..74 -> 内容主纵轴严格落在 X=74
  static const _trackPctTrail = 38.0; // 主轨右侧固定百分比槽（8px 间距 + 30px 等宽数字），保证全员轨道 100% 同终线

  @override
  void initState() {
    super.initState();
    _unroll.animateTo(1.0, curve: Motion.curve);
  }

  @override
  void dispose() {
    _unroll.dispose();
    super.dispose();
  }

  void _onPullDragUpdate(DragUpdateDetails d) {
    setState(() {
      _dragUpPx = (_dragUpPx - d.delta.dy).clamp(0.0, 140.0);
    });
  }

  void _onPullDragEnd(DragEndDetails d) {
    if (_dragUpPx >= 34.0 || d.velocity.pixelsPerSecond.dy < -240.0) {
      widget.onClose();
    } else if (_dragUpPx > 0) {
      setState(() => _dragUpPx = 0.0);
    }
  }

  @override
  Widget build(BuildContext context) {
    final snap = widget.snapshot;
    final activeCount = snap.activeRuns.length - snap.blockedCount;
    final blockedCount = snap.blockedCount;
    final isTight = widget.width < 480.0;

    final leadProgress = snap.activeRuns.isEmpty
        ? 0.0
        : snap.activeRuns.map((e) => e.progress).reduce(math.max).clamp(0.06, 1.0);
    final allBlocked = snap.activeRuns.isNotEmpty && snap.maxRemainingMinutes == null && snap.blockedCount > 0;
    final upcomingRoutines = [
      for (final r in snap.routines)
        if (r.enabled && r.status == RoutineStatus.upcoming) r,
    ];

    final br = BorderRadius.circular(_outerRadius);
    final disableAnim = MediaQuery.disableAnimationsOf(context);

    return Theme(
      data: _hudGlassTheme,
      child: DecoratedBox(
        key: const ValueKey('squad-progress-panel'),
        decoration: ShapeDecoration(
          shape: RoundedSuperellipseBorder(borderRadius: br),
          shadows: const [
            BoxShadow(color: Color(0x400E183A), offset: Offset(0, 18), blurRadius: 40, spreadRadius: -12),
            BoxShadow(color: Color(0x140E183A), offset: Offset(0, 2), blurRadius: 8),
          ],
        ),
        child: ClipRSuperellipse(
          borderRadius: br,
          child: BackdropFilter(
            filter: ui.ImageFilter.compose(
              outer: const ui.ColorFilter.matrix(_liquidSaturate),
              inner: ui.ImageFilter.blur(sigmaX: 34, sigmaY: 34),
            ),
            child: Container(
              width: widget.width,
              constraints: BoxConstraints(maxHeight: widget.maxHeight),
              decoration: ShapeDecoration(
                gradient: const LinearGradient(
                  begin: Alignment.topLeft,
                  end: Alignment.bottomRight,
                  colors: [Color(0xDAFFFFFF), Color(0xC0FCFAF7), Color(0xCCF7F4EE)],
                  stops: [0.0, 0.56, 1.0],
                ),
                shape: RoundedSuperellipseBorder(
                  borderRadius: br,
                  side: const BorderSide(color: Color(0xB8FFFFFF), width: 0.75),
                ),
              ),
              child: Material(
                type: MaterialType.transparency,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    // 1. 顶栏（高 40px，中线 Y=36 严格齐平左侧「待办」；左右严格锁在 X=16 与 X=W-16）。
                    GestureDetector(
                      behavior: HitTestBehavior.opaque,
                      onTap: widget.onClose,
                      onVerticalDragUpdate: _onPullDragUpdate,
                      onVerticalDragEnd: _onPullDragEnd,
                      child: SizedBox(
                        height: 40.0,
                        child: Padding(
                          padding: const EdgeInsets.symmetric(horizontal: _outerGutter),
                          child: Row(
                            children: [
                              Container(
                                width: 6.5,
                                height: 6.5,
                                decoration: BoxDecoration(
                                  shape: BoxShape.circle,
                                  color: allBlocked
                                      ? const Color(0xFFE0312B)
                                      : widget.activeSquads.isNotEmpty
                                      ? const Color(0xFFD49D2A)
                                      : snap.paused.isNotEmpty
                                      ? pausedLabelColor
                                      : const Color(0x4514171F),
                                ),
                              ),
                              const SizedBox(width: 8),
                              Text(
                                tr('小组进程'),
                                style: TextStyle(
                                  fontSize: 13.5,
                                  fontWeight: FontWeight.w600,
                                  letterSpacing: -0.2,
                                  color: _ink,
                                ),
                              ),
                              if (widget.activeSquads.isNotEmpty && snap.paused.isEmpty) ...[
                                const SizedBox(width: 6),
                                Text(
                                  tr('· {activeSquadsCount} 组进行中', {'activeSquadsCount': widget.activeSquads.length}),
                                  style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w500, color: _ink3),
                                ),
                              ],
                              Expanded(
                                child: Align(
                                  alignment: Alignment.centerRight,
                                  child: FittedBox(
                                    fit: BoxFit.scaleDown,
                                    child: snap.paused.isEmpty
                                        ? _PanelSummaryBadge(
                                            activeCount: activeCount,
                                            blockedCount: blockedCount,
                                            fallback: snap.topSummaryEta,
                                          )
                                        : Text(
                                            snap.topSummaryEta,
                                            style: const TextStyle(fontSize: 11.5, color: pausedLabelColor),
                                          ),
                                  ),
                                ),
                              ),
                              const SizedBox(width: 8),
                              _CurtainRollUpButton(onTap: widget.onClose),
                            ],
                          ),
                        ),
                      ),
                    ),
                    // 2. 顶栏底缘 2px 发光总进度细线，呼应由顶部进度条原地拉下。
                    _HeaderProgressSeam(progress: leadProgress, allBlocked: allBlocked),
                    // 3. 向下平滑展开的瑞士网格正文区（不使用 Transform，确保 BackdropFilter 清晰无伪影）。
                    Flexible(
                      child: AnimatedBuilder(
                        animation: _unroll,
                        builder: (context, child) {
                          final baseFactor = disableAnim ? 1.0 : _unroll.value;
                          final dragFactor = (_dragUpPx / 160.0).clamp(0.0, 0.55);
                          final factor = (baseFactor - dragFactor).clamp(0.0, 1.0);
                          return ClipRect(
                            child: Align(alignment: Alignment.topCenter, heightFactor: factor, child: child),
                          );
                        },
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            Flexible(
                              child: SingleChildScrollView(
                                padding: const EdgeInsets.fromLTRB(_hoverMargin, 6, _hoverMargin, 2),
                                child: Column(
                                  mainAxisSize: MainAxisSize.min,
                                  crossAxisAlignment: CrossAxisAlignment.stretch,
                                  children: [
                                    for (final actor in snap.paused.values)
                                      _PausedActorRow(
                                        key: ValueKey('squad-paused-${actor.id}'),
                                        actor: actor,
                                        onTap: () => actor.leadId == null
                                            ? widget.onOpenLead(actor.id)
                                            : widget.onOpenSubAgent(actor.leadId!, actor.id),
                                      ),
                                    if (widget.activeSquads.isEmpty && snap.paused.isEmpty)
                                      Padding(
                                        padding: const EdgeInsets.symmetric(horizontal: _rowPaddingH, vertical: 16),
                                        child: Container(
                                          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 16),
                                          decoration: BoxDecoration(
                                            color: const Color(0x48FFFFFF),
                                            borderRadius: BorderRadius.circular(14),
                                          ),
                                          child: Text(
                                            tr('当前没有执行中的小组进程，所有小组均在轨待命。'),
                                            textAlign: TextAlign.center,
                                            style: TextStyle(fontSize: 11.5, color: _ink2),
                                          ),
                                        ),
                                      )
                                    else
                                      for (var i = 0; i < widget.activeSquads.length; i++) ...[
                                        if (i > 0)
                                          // Apple HIG 经典内缩分隔线：起点精确落在内容主纵轴 X=74（12 + 10 + 40 + 12），右端落在 X=W-22。
                                          const Padding(
                                            padding: EdgeInsets.only(
                                              left: _rowPaddingH + _leadingColW + _leadingGap,
                                              right: _rowPaddingH,
                                            ),
                                            child: Divider(height: 1, thickness: 0.6, color: Color(0x1414171F)),
                                          ),
                                        _SwissSquadRow(
                                          key: ValueKey('squad-card-${widget.activeSquads[i].leadAgentId}'),
                                          group: widget.activeSquads[i],
                                          leadingColWidth: _leadingColW,
                                          leadingGap: _leadingGap,
                                          trackPctTrail: _trackPctTrail,
                                          rowPaddingH: _rowPaddingH,
                                          isTight: isTight,
                                          clock: widget.clock,
                                          frozen: widget.frozen,
                                          onOpenLead: () => widget.onOpenLead(widget.activeSquads[i].leadAgentId),
                                          onOpenSubAgent: (subId) =>
                                              widget.onOpenSubAgent(widget.activeSquads[i].leadAgentId, subId),
                                        ),
                                      ],
                                    // 接下来 · 今日日程（左列 40px 时刻对齐行星列，事件标题对齐 X=74，耗时对齐右墙 X=W-22）。
                                    if (upcomingRoutines.isNotEmpty) ...[
                                      const Padding(
                                        padding: EdgeInsets.fromLTRB(_rowPaddingH, 6, _rowPaddingH, 0),
                                        child: Divider(height: 1, thickness: 0.6, color: Color(0x1614171F)),
                                      ),
                                      _UpcomingCalendarStrip(
                                        routines: upcomingRoutines,
                                        leadingColWidth: _leadingColW,
                                        leadingGap: _leadingGap,
                                        rowPaddingH: _rowPaddingH,
                                        clock: widget.clock,
                                        frozen: widget.frozen,
                                        onOpenLead: widget.onOpenLead,
                                      ),
                                    ],
                                    // 待命小组（标签落左列 X=22..62，裸浮行星列从 X=74 起左对齐顺排）。
                                    if (widget.standbySquads.isNotEmpty) ...[
                                      const Padding(
                                        padding: EdgeInsets.fromLTRB(_rowPaddingH, 6, _rowPaddingH, 0),
                                        child: Divider(height: 1, thickness: 0.6, color: Color(0x1614171F)),
                                      ),
                                      _SwissStandbyStrip(
                                        standby: widget.standbySquads,
                                        leadingColWidth: _leadingColW,
                                        leadingGap: _leadingGap,
                                        rowPaddingH: _rowPaddingH,
                                        clock: widget.clock,
                                        frozen: widget.frozen,
                                        onOpenLead: widget.onOpenLead,
                                      ),
                                    ],
                                  ],
                                ),
                              ),
                            ),
                            // 4. 底部拉帘收起把手（可点击或向上拖拽卷回原进度条）。
                            _CurtainPullHandle(
                              onTap: widget.onClose,
                              onDragUpdate: _onPullDragUpdate,
                              onDragEnd: _onPullDragEnd,
                            ),
                          ],
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _HeaderProgressSeam extends StatelessWidget {
  const _HeaderProgressSeam({required this.progress, required this.allBlocked});

  final double progress;
  final bool allBlocked;

  @override
  Widget build(BuildContext context) {
    final fillGradient = allBlocked
        ? const LinearGradient(colors: [Color(0x55E0312B), Color(0xE0E0312B)])
        : const LinearGradient(colors: [Color(0x452E72F0), Color(0xC8D49D2A), Color(0xFFF0C869)]);
    return SizedBox(
      height: 2.0,
      child: Stack(
        fit: StackFit.expand,
        children: [
          const ColoredBox(color: Color(0x1214171F)),
          if (progress > 0)
            Align(
              alignment: Alignment.centerLeft,
              child: FractionallySizedBox(
                widthFactor: progress.clamp(0.04, 1.0),
                heightFactor: 1.0,
                child: DecoratedBox(decoration: BoxDecoration(gradient: fillGradient)),
              ),
            ),
        ],
      ),
    );
  }
}

class _CurtainRollUpButton extends StatefulWidget {
  const _CurtainRollUpButton({required this.onTap});

  final VoidCallback onTap;

  @override
  State<_CurtainRollUpButton> createState() => _CurtainRollUpButtonState();
}

class _CurtainRollUpButtonState extends State<_CurtainRollUpButton> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tr('收起卷帘（Esc 或上拉）'),
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          key: const ValueKey('progress-panel-close'),
          behavior: HitTestBehavior.opaque,
          onTap: widget.onTap,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 150),
            curve: Motion.curve,
            width: 24,
            height: 24,
            decoration: BoxDecoration(
              shape: BoxShape.circle,
              color: _hovered ? const Color(0x1A14171F) : const Color(0x0D14171F),
            ),
            child: Icon(Icons.keyboard_arrow_up_rounded, size: 16, color: _hovered ? _ink : _ink2),
          ),
        ),
      ),
    );
  }
}

class _CurtainPullHandle extends StatefulWidget {
  const _CurtainPullHandle({required this.onTap, required this.onDragUpdate, required this.onDragEnd});

  final VoidCallback onTap;
  final GestureDragUpdateCallback onDragUpdate;
  final GestureDragEndCallback onDragEnd;

  @override
  State<_CurtainPullHandle> createState() => _CurtainPullHandleState();
}

class _CurtainPullHandleState extends State<_CurtainPullHandle> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        key: const ValueKey('progress-panel-handle'),
        behavior: HitTestBehavior.opaque,
        onTap: widget.onTap,
        onVerticalDragUpdate: widget.onDragUpdate,
        onVerticalDragEnd: widget.onDragEnd,
        child: SizedBox(
          height: 18,
          child: Center(
            child: AnimatedContainer(
              duration: const Duration(milliseconds: 150),
              curve: Motion.curve,
              width: _hovered ? 46 : 36,
              height: 3.5,
              decoration: BoxDecoration(
                color: _hovered ? const Color(0x4714171F) : const Color(0x2614171F),
                borderRadius: BorderRadius.circular(999),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _PausedActorRow extends StatelessWidget {
  const _PausedActorRow({super.key, required this.actor, required this.onTap});

  final PausedActor actor;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    // 暂停推送可能早于取消本轮，只保留任务名，避免把临时的“正在处理”当成标题。
    final titles = actor.runs.where((r) => r.source != TaskProgressSource.backendTurn).map((r) => r.title).join(' · ');
    return Semantics(
      button: true,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
          child: Row(
            children: [
              const Icon(Icons.pause_circle_filled_rounded, size: 16, color: pausedLabelColor),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  titles.isEmpty ? actor.name : '${actor.name} · $titles',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(fontSize: 12, color: _ink),
                ),
              ),
              const SizedBox(width: 8),
              Text(tr('已暂停'), style: const TextStyle(fontSize: 11.5, color: pausedLabelColor)),
              const Icon(Icons.chevron_right_rounded, size: 16, color: pausedLabelColor),
            ],
          ),
        ),
      ),
    );
  }
}

class _PanelSummaryBadge extends StatelessWidget {
  const _PanelSummaryBadge({required this.activeCount, required this.blockedCount, required this.fallback});

  final int activeCount;
  final int blockedCount;
  final String fallback;

  @override
  Widget build(BuildContext context) {
    const base = TextStyle(
      fontSize: 11.5,
      fontWeight: FontWeight.w500,
      color: _ink2,
      fontFeatures: [FontFeature.tabularFigures()],
    );
    const blockedStyle = TextStyle(
      fontSize: 11.5,
      fontWeight: FontWeight.w600,
      color: Color(0xFFC8251E),
      fontFeatures: [FontFeature.tabularFigures()],
    );
    if (activeCount > 0 && blockedCount > 0) {
      return Text.rich(
        TextSpan(
          style: base,
          children: [
            TextSpan(text: '$activeCount active'),
            const TextSpan(
              text: ' · ',
              style: TextStyle(color: _ink3),
            ),
            TextSpan(text: '$blockedCount blocked', style: blockedStyle),
          ],
        ),
      );
    }
    return Text(fallback, style: blockedCount > 0 ? blockedStyle : base);
  }
}

enum _TrajectoryTone { active, routine, blocked }

/// Swiss-Grid 两轴小组进程行：
///   - 严格 `CrossAxisAlignment.start` 光学顶对齐：左侧 40px 轨内 36px 行星弧永稳锁在组长首两行高度上，绝不随小兵数量漂移；
///   - 右侧内容主轴（`X = 68 .. W - 16`）：
///       * 首行基线对齐：「小组名 · 任务名」在左，纯剩余时间（`~14 min left` / `38m blocked`）钉死在右墙 `X = W - 16`；
///       * 次行主航迹：`0%` 起于 `X = 68`，`100%` 止于 `X = W - 54`，右侧 30px 百分比钉死在 `X = W - 16`；
///       * 伴飞小兵：直接嵌套在同一 `X = 68 .. W - 16` 纵轴内，剩余时间钉死同一右墙，发丝微轨共享同一 `0%..100%` 跨度。
class _SwissSquadRow extends StatefulWidget {
  const _SwissSquadRow({
    super.key,
    required this.group,
    required this.leadingColWidth,
    required this.leadingGap,
    required this.trackPctTrail,
    required this.rowPaddingH,
    required this.isTight,
    required this.clock,
    required this.frozen,
    required this.onOpenLead,
    required this.onOpenSubAgent,
  });

  final TaskSquadGroup group;
  final double leadingColWidth;
  final double leadingGap;
  final double trackPctTrail;
  final double rowPaddingH;
  final bool isTight;
  final ValueListenable<double>? clock;
  final bool frozen;
  final VoidCallback onOpenLead;
  final ValueChanged<String> onOpenSubAgent;

  @override
  State<_SwissSquadRow> createState() => _SwissSquadRowState();
}

class _SwissSquadRowState extends State<_SwissSquadRow> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final group = widget.group;
    final maxEta = group.maxRemainingMinutes;
    final maxBlocked = group.maxBlockedMinutes;
    final isBlockedOnly = maxEta == null && group.hasBlocked;
    final primaryLead = group.leadRuns.isNotEmpty ? group.leadRuns.first : null;
    final isRoutine = primaryLead?.isRoutine ?? false;
    final tone = (primaryLead?.isBlocked ?? isBlockedOnly)
        ? _TrajectoryTone.blocked
        : isRoutine
        ? _TrajectoryTone.routine
        : _TrajectoryTone.active;

    final ringColor = switch (tone) {
      _TrajectoryTone.blocked => const Color(0xFFE0312B),
      _TrajectoryTone.routine => const Color(0xFFC98E1A),
      _TrajectoryTone.active => const Color(0xFF2E72F0),
    };

    final leadEtaMinutes = primaryLead != null ? (primaryLead.isBlocked ? null : primaryLead.etaMinutes) : maxEta;
    final leadBlockedMinutes = primaryLead != null
        ? (primaryLead.isBlocked ? (primaryLead.blockedMinutes ?? 1) : null)
        : (isBlockedOnly ? (maxBlocked ?? 1) : null);

    // 整组唯一一层克制柔光底（约 32% 柔白，绝不与子项叠加双框或互斥开关），鼠标在组长与小兵间滑动全程稳如泰山。
    final bgDecoration = isBlockedOnly
        ? BoxDecoration(
            borderRadius: BorderRadius.circular(14),
            gradient: LinearGradient(
              colors: _hovered
                  ? const [Color(0x18E0312B), Color(0x0AE0312B), Color(0x38FFFFFF)]
                  : const [Color(0x12E0312B), Color(0x05E0312B), Color(0x00E0312B)],
              stops: const [0.0, 0.65, 1.0],
            ),
          )
        : BoxDecoration(
            borderRadius: BorderRadius.circular(14),
            color: _hovered ? const Color(0x52FFFFFF) : const Color(0x00FFFFFF),
          );

    final pctColor = switch (tone) {
      _TrajectoryTone.blocked => _hovered ? const Color(0xFFA6140E) : const Color(0xFFC8251E),
      _TrajectoryTone.routine => _hovered ? const Color(0xCC9A6708) : const Color(0x6614171F),
      _TrajectoryTone.active => _hovered ? const Color(0xCC1E60D8) : const Color(0x6614171F),
    };

    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 150),
        curve: Motion.curve,
        margin: const EdgeInsets.symmetric(vertical: 2),
        padding: EdgeInsets.symmetric(horizontal: widget.rowPaddingH, vertical: 10),
        decoration: bgDecoration,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            // 网格线 ①：固定 40px 左轨，光学顶对齐（仅微沉 1px 与主行两行视觉中线对齐，永不漂移）。
            GestureDetector(
              key: ValueKey('squad-header-${group.leadAgentId}'),
              behavior: HitTestBehavior.opaque,
              onTap: widget.onOpenLead,
              child: SizedBox(
                width: widget.leadingColWidth,
                child: Padding(
                  padding: const EdgeInsets.only(top: 1),
                  child: Center(
                    child: _OrbitalPlanetDial(
                      size: 36.0,
                      progress: group.leadProgress,
                      ringColor: ringColor,
                      blocked: isBlockedOnly,
                      child: MiniaturizedActorBadge(
                        celestial: group.celestial,
                        size: 25.0,
                        seed: group.actorSeed,
                        highlighted: _hovered,
                        blocked: isBlockedOnly,
                        frozen: widget.frozen,
                        clock: widget.clock,
                      ),
                    ),
                  ),
                ),
              ),
            ),
            SizedBox(width: widget.leadingGap),
            // 网格线 ② -> ④：统一内容主轴（主任务 + 主航迹 + 同轴嵌套小兵，所有时间与百分比齐平右墙）。
            Expanded(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  GestureDetector(
                    key: primaryLead != null ? ValueKey('squad-task-${primaryLead.id}') : null,
                    behavior: HitTestBehavior.opaque,
                    onTap: widget.onOpenLead,
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        // 主行：单基线「小组名 · 任务名」+ 右墙唯一剩余时间（全色值 150ms 平滑过渡，字重全程锁定不抖动）。
                        Row(
                          crossAxisAlignment: CrossAxisAlignment.baseline,
                          textBaseline: TextBaseline.alphabetic,
                          children: [
                            Expanded(
                              child: TweenAnimationBuilder<double>(
                                tween: Tween<double>(end: _hovered ? 1.0 : 0.0),
                                duration: const Duration(milliseconds: 150),
                                curve: Motion.curve,
                                builder: (context, t, _) => Text.rich(
                                  TextSpan(
                                    children: [
                                      TextSpan(
                                        text: group.squadDisplayName,
                                        style: const TextStyle(
                                          fontSize: 13,
                                          fontWeight: FontWeight.w600,
                                          letterSpacing: -0.2,
                                          color: _ink,
                                        ),
                                      ),
                                      const TextSpan(
                                        text: '  ·  ',
                                        style: TextStyle(fontSize: 12, color: Color(0x4514171F)),
                                      ),
                                      TextSpan(
                                        text:
                                            primaryLead?.title ??
                                            tr('{subAgentRunsCount} 名小兵协同推进中', {
                                              'subAgentRunsCount': group.subAgentRuns.length,
                                            }),
                                        style: TextStyle(
                                          fontSize: 12.5,
                                          fontWeight: FontWeight.w500,
                                          letterSpacing: -0.1,
                                          color: Color.lerp(_ink2, _ink, t)!,
                                        ),
                                      ),
                                    ],
                                  ),
                                  maxLines: widget.isTight ? 2 : 1,
                                  overflow: TextOverflow.ellipsis,
                                ),
                              ),
                            ),
                            const SizedBox(width: 12),
                            _InlineLeadEta(
                              etaMinutes: leadEtaMinutes,
                              blockedMinutes: leadBlockedMinutes,
                              tone: tone,
                              hovered: _hovered,
                            ),
                          ],
                        ),
                        const SizedBox(height: 7),
                        // 主航迹：X=74 到 X=W-60，右端 30px 百分比严格齐平右墙 X=W-22（锁定 w500 零字宽跳动）。
                        Row(
                          crossAxisAlignment: CrossAxisAlignment.center,
                          children: [
                            Expanded(
                              child: _CelestialTrajectoryTrack(
                                progress: primaryLead?.progress ?? group.leadProgress,
                                tone: tone,
                                emphasized: _hovered,
                              ),
                            ),
                            SizedBox(
                              width: widget.trackPctTrail,
                              child: AnimatedDefaultTextStyle(
                                duration: const Duration(milliseconds: 150),
                                curve: Motion.curve,
                                style: TextStyle(
                                  fontSize: 10.5,
                                  fontWeight: FontWeight.w500,
                                  color: pctColor,
                                  fontFeatures: const [FontFeature.tabularFigures()],
                                ),
                                child: Text(
                                  '${primaryLead?.progressPercent ?? (group.leadProgress * 100).round()}%',
                                  textAlign: TextAlign.right,
                                ),
                              ),
                            ),
                          ],
                        ),
                      ],
                    ),
                  ),
                  // 额外并发主任务（若有）。
                  if (group.leadRuns.length > 1)
                    for (final extra in group.leadRuns.skip(1)) ...[
                      const SizedBox(height: 8),
                      GestureDetector(
                        key: ValueKey('squad-task-${extra.id}'),
                        behavior: HitTestBehavior.opaque,
                        onTap: widget.onOpenLead,
                        child: _ExtraLeadTrajectory(item: extra, trackPctTrail: widget.trackPctTrail),
                      ),
                    ],
                  // 伴飞小兵：直接嵌套在同一 X=74..W-22 主轴，无二次叠框，仅做纯内容静默微馈（文字加深 + 耗时平滑亮色 + 发丝微亮）。
                  if (group.subAgentRuns.isNotEmpty) ...[
                    const SizedBox(height: 8),
                    for (var j = 0; j < group.subAgentRuns.length; j++) ...[
                      if (j > 0) const SizedBox(height: 5),
                      _SwissSubAgentOrbit(
                        key: ValueKey('squad-sub-${group.subAgentRuns[j].id}'),
                        item: group.subAgentRuns[j],
                        trackPctTrail: widget.trackPctTrail,
                        isTight: widget.isTight,
                        clock: widget.clock,
                        frozen: widget.frozen,
                        onTap: () {
                          final sid = group.subAgentRuns[j].subAgentId;
                          if (sid != null) {
                            widget.onOpenSubAgent(sid);
                          } else {
                            widget.onOpenLead();
                          }
                        },
                      ),
                    ],
                  ],
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// 统一右墙上的主任务纯剩余时间（单行基线对齐，150ms 平滑语义变色、字重锁定不抖动，绝不标具体钟点时刻）。
class _InlineLeadEta extends StatelessWidget {
  const _InlineLeadEta({
    required this.etaMinutes,
    required this.blockedMinutes,
    required this.tone,
    required this.hovered,
  });

  final int? etaMinutes;
  final int? blockedMinutes;
  final _TrajectoryTone tone;
  final bool hovered;

  @override
  Widget build(BuildContext context) {
    return TweenAnimationBuilder<double>(
      tween: Tween<double>(end: hovered ? 1.0 : 0.0),
      duration: const Duration(milliseconds: 150),
      curve: Motion.curve,
      builder: (context, t, _) {
        if (blockedMinutes != null) {
          final numColor = Color.lerp(const Color(0xFFC8251E), const Color(0xFFA6140E), t)!;
          final unitColor = Color.lerp(const Color(0xD4C8251E), const Color(0xFFC8251E), t)!;
          return Text.rich(
            TextSpan(
              children: [
                TextSpan(
                  text: '${blockedMinutes!}m',
                  style: TextStyle(
                    fontSize: 13.5,
                    fontWeight: FontWeight.w600,
                    letterSpacing: -0.3,
                    color: numColor,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
                TextSpan(
                  text: ' blocked',
                  style: TextStyle(fontSize: 10.5, fontWeight: FontWeight.w600, color: unitColor),
                ),
              ],
            ),
            textAlign: TextAlign.right,
          );
        }

        final (idleNum, hoverNum, idleUnit, hoverUnit) = switch (tone) {
          _TrajectoryTone.active => (_ink, const Color(0xFF1E60D8), _ink3, const Color(0xBD1E60D8)),
          _TrajectoryTone.routine => (_ink, const Color(0xFFA8710A), _ink3, const Color(0xBD9A6708)),
          _TrajectoryTone.blocked => (
            const Color(0xFFC8251E),
            const Color(0xFFA6140E),
            const Color(0xD4C8251E),
            const Color(0xFFC8251E),
          ),
        };
        final activeNumColor = Color.lerp(idleNum, hoverNum, t)!;
        final activeUnitColor = Color.lerp(idleUnit, hoverUnit, t)!;

        if (etaMinutes == null) {
          return Text(
            'active',
            textAlign: TextAlign.right,
            style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w500, color: Color.lerp(_ink2, hoverNum, t)!),
          );
        }

        final m = etaMinutes!;
        final numText = m <= 1
            ? '<1'
            : m < 60
            ? '~$m'
            : formatEtaRemaining(m);
        final unitText = m < 60 ? ' min left' : ' left';
        return Text.rich(
          TextSpan(
            children: [
              TextSpan(
                text: numText,
                style: TextStyle(
                  fontSize: m < 60 ? 14 : 13,
                  fontWeight: FontWeight.w600,
                  letterSpacing: m < 60 ? -0.4 : -0.3,
                  color: activeNumColor,
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
              ),
              TextSpan(
                text: unitText,
                style: TextStyle(fontSize: 10.5, fontWeight: FontWeight.w500, color: activeUnitColor),
              ),
            ],
          ),
          textAlign: TextAlign.right,
        );
      },
    );
  }
}

/// 极细天体进度弧包裹纯裸浮真实 GPU 行星（无圆框、无底盘，末端带微光星点）。
class _OrbitalPlanetDial extends StatelessWidget {
  const _OrbitalPlanetDial({
    required this.size,
    required this.progress,
    required this.ringColor,
    required this.blocked,
    required this.child,
  });

  final double size;
  final double progress;
  final Color ringColor;
  final bool blocked;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return SizedBox.square(
      dimension: size,
      child: Stack(
        clipBehavior: Clip.none,
        alignment: Alignment.center,
        children: [
          CustomPaint(
            size: Size.square(size),
            painter: _RingArcPainter(
              progress: progress,
              color: ringColor,
              trackColor: blocked ? const Color(0x28E0312B) : const Color(0x1514171F),
            ),
          ),
          child,
        ],
      ),
    );
  }
}

class _RingArcPainter extends CustomPainter {
  const _RingArcPainter({required this.progress, required this.color, required this.trackColor});

  final double progress;
  final Color color;
  final Color trackColor;

  @override
  void paint(Canvas canvas, Size size) {
    final center = Offset(size.width / 2, size.height / 2);
    final radius = size.width / 2 - 1.6;
    const stroke = 1.5;
    final trackPaint = Paint()
      ..color = trackColor
      ..style = PaintingStyle.stroke
      ..strokeWidth = stroke;
    canvas.drawCircle(center, radius, trackPaint);

    final sweep = (progress.clamp(0.04, 1.0)) * math.pi * 2;
    final arcPaint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = stroke + 0.15
      ..strokeCap = StrokeCap.round;
    canvas.drawArc(Rect.fromCircle(center: center, radius: radius), -math.pi / 2, sweep, false, arcPaint);

    final tipAngle = -math.pi / 2 + sweep;
    final tip = Offset(center.dx + math.cos(tipAngle) * radius, center.dy + math.sin(tipAngle) * radius);
    canvas.drawCircle(tip, 1.9, Paint()..color = color);
    canvas.drawCircle(tip, 0.85, Paint()..color = const Color(0xF0FFFFFF));
  }

  @override
  bool shouldRepaint(_RingArcPainter old) =>
      old.progress != progress || old.color != color || old.trackColor != trackColor;
}

/// 3px 轻盈天体发光航迹（方向流光 + 发光航首 + 100% 终点微星）。
class _CelestialTrajectoryTrack extends StatelessWidget {
  const _CelestialTrajectoryTrack({
    required this.progress,
    required this.tone,
    this.emphasized = false,
    this.height = 3.0,
  });

  final double progress;
  final _TrajectoryTone tone;
  final bool emphasized;
  final double height;

  @override
  Widget build(BuildContext context) {
    final clamped = progress.clamp(0.04, 0.99);
    final fillGradient = switch (tone) {
      _TrajectoryTone.active => const LinearGradient(
        colors: [Color(0x3D2E72F0), Color(0xEB2E72F0), Color(0xFF6AA8FF)],
        stops: [0.0, 0.72, 1.0],
      ),
      _TrajectoryTone.routine => const LinearGradient(
        colors: [Color(0x42C4963A), Color(0xEBD49D2A), Color(0xFFF2CC72)],
        stops: [0.0, 0.70, 1.0],
      ),
      _TrajectoryTone.blocked => const LinearGradient(colors: [Color(0x3DE0312B), Color(0xFFE0312B)]),
    };
    final headRingColor = switch (tone) {
      _TrajectoryTone.active => const Color(0xFF2E72F0),
      _TrajectoryTone.routine => const Color(0xFFC98E1A),
      _TrajectoryTone.blocked => const Color(0xFFFFFFFF),
    };
    final headFillColor = tone == _TrajectoryTone.blocked ? const Color(0xFFE0312B) : const Color(0xFFFFFFFF);
    final headGlowColor = switch (tone) {
      _TrajectoryTone.active => const Color(0x382E72F0),
      _TrajectoryTone.routine => const Color(0x47D49D2A),
      _TrajectoryTone.blocked => const Color(0x4DE0312B),
    };

    const laneHeight = 10.0;
    const headSize = 8.0;

    return SizedBox(
      height: laneHeight,
      child: LayoutBuilder(
        builder: (context, c) {
          final trackW = c.maxWidth;
          final headX = (trackW * clamped)
              .clamp(headSize / 2, math.max(headSize / 2, trackW - headSize / 2))
              .toDouble();
          final trackTop = (laneHeight - height) / 2;
          return Stack(
            clipBehavior: Clip.none,
            alignment: Alignment.centerLeft,
            children: [
              Positioned(
                left: 0,
                right: 0,
                top: trackTop,
                height: height,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: tone == _TrajectoryTone.blocked ? const Color(0x18E0312B) : const Color(0x1414171F),
                    borderRadius: BorderRadius.circular(999),
                  ),
                ),
              ),
              Positioned(
                right: 0,
                top: (laneHeight - 3.5) / 2,
                child: Container(
                  width: 3.5,
                  height: 3.5,
                  decoration: const BoxDecoration(shape: BoxShape.circle, color: Color(0x2E14171F)),
                ),
              ),
              Positioned(
                left: 0,
                top: trackTop,
                width: headX,
                height: height,
                child: DecoratedBox(
                  decoration: BoxDecoration(gradient: fillGradient, borderRadius: BorderRadius.circular(999)),
                ),
              ),
              Positioned(
                left: headX - headSize / 2,
                top: (laneHeight - headSize) / 2,
                child: AnimatedContainer(
                  duration: const Duration(milliseconds: 160),
                  curve: Motion.curve,
                  width: headSize,
                  height: headSize,
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    color: headFillColor,
                    border: Border.all(color: headRingColor, width: 1.8),
                    boxShadow: [
                      BoxShadow(
                        color: headGlowColor,
                        blurRadius: emphasized ? 9 : 6,
                        spreadRadius: emphasized ? 2.6 : 1.6,
                      ),
                    ],
                  ),
                ),
              ),
            ],
          );
        },
      ),
    );
  }
}

/// 同一组长名下的额外并发主任务（保持同轴与统一右墙）。
class _ExtraLeadTrajectory extends StatelessWidget {
  const _ExtraLeadTrajectory({required this.item, required this.trackPctTrail});

  final TaskProgressItem item;
  final double trackPctTrail;

  @override
  Widget build(BuildContext context) {
    final tone = item.isBlocked
        ? _TrajectoryTone.blocked
        : item.isRoutine
        ? _TrajectoryTone.routine
        : _TrajectoryTone.active;
    final etaText = item.isBlocked
        ? 'blocked'
        : item.etaMinutes != null
        ? formatEtaRemaining(item.etaMinutes!)
        : '${item.progressPercent}%';
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                item.title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(fontSize: 11.5, fontWeight: FontWeight.w500, color: _ink2),
              ),
            ),
            const SizedBox(width: 12),
            Text(
              etaText,
              style: TextStyle(
                fontSize: 10.5,
                fontWeight: FontWeight.w500,
                color: item.isBlocked ? const Color(0xFFC8251E) : _ink3,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ],
        ),
        const SizedBox(height: 3),
        Row(
          children: [
            Expanded(
              child: _CelestialTrajectoryTrack(progress: item.progress, tone: tone, height: 2.2),
            ),
            SizedBox(width: trackPctTrail),
          ],
        ),
      ],
    );
  }
}

/// 瑞士网格嵌套伴飞小兵行：文字齐平 X=74，剩余时间齐平右墙 X=W-22，发丝微轨共享同一 0%..100% 跨度（X=74..W-60）；
/// 不弹第二层嵌套底框、不改字重、不放大跳动，仅以 150ms 平滑的内容微馈（标题变清晰 + 耗时点亮温润古金/朱红 + 发丝微亮）安静回应悬停。
class _SwissSubAgentOrbit extends StatefulWidget {
  const _SwissSubAgentOrbit({
    super.key,
    required this.item,
    required this.trackPctTrail,
    required this.isTight,
    required this.clock,
    required this.frozen,
    required this.onTap,
  });

  final TaskProgressItem item;
  final double trackPctTrail;
  final bool isTight;
  final ValueListenable<double>? clock;
  final bool frozen;
  final VoidCallback onTap;

  @override
  State<_SwissSubAgentOrbit> createState() => _SwissSubAgentOrbitState();
}

class _SwissSubAgentOrbitState extends State<_SwissSubAgentOrbit> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final item = widget.item;
    final clamped = item.progress.clamp(0.05, 0.96);
    final etaLabel = item.isBlocked
        ? 'blocked'
        : item.etaMinutes != null
        ? formatEtaRemaining(item.etaMinutes!)
        : '${item.progressPercent}%';
    const charmSize = 15.0;

    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: widget.onTap,
        child: TweenAnimationBuilder<double>(
          tween: Tween<double>(end: _hovered ? 1.0 : 0.0),
          duration: const Duration(milliseconds: 150),
          curve: Motion.curve,
          builder: (context, t, _) {
            final titleColor = item.isBlocked
                ? Color.lerp(const Color(0xFFC8251E), const Color(0xFFA6140E), t)!
                : Color.lerp(_ink2, _ink, t)!;
            final etaColor = item.isBlocked
                ? Color.lerp(const Color(0xFFC8251E), const Color(0xFFA6140E), t)!
                : Color.lerp(_ink3, const Color(0xFFA8710A), t)!;
            final trailGradient = item.isBlocked
                ? LinearGradient(
                    colors: [
                      Color.lerp(const Color(0x22E0312B), const Color(0x38E0312B), t)!,
                      Color.lerp(const Color(0xA6E0312B), const Color(0xD9E0312B), t)!,
                    ],
                  )
                : LinearGradient(
                    colors: [
                      Color.lerp(const Color(0x1614171F), const Color(0x2614171F), t)!,
                      Color.lerp(const Color(0xADBA8E3A), const Color(0xE0C9901E), t)!,
                    ],
                  );
            return Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  crossAxisAlignment: CrossAxisAlignment.baseline,
                  textBaseline: TextBaseline.alphabetic,
                  children: [
                    Expanded(
                      child: Text(
                        !widget.isTight && item.title.isNotEmpty ? '${item.agentName} · ${item.title}' : item.agentName,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontSize: 11, fontWeight: FontWeight.w500, color: titleColor),
                      ),
                    ),
                    const SizedBox(width: 12),
                    Text(
                      etaLabel,
                      textAlign: TextAlign.right,
                      style: TextStyle(
                        fontSize: 10.5,
                        fontWeight: item.isBlocked ? FontWeight.w600 : FontWeight.w500,
                        color: etaColor,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 1),
                Row(
                  children: [
                    Expanded(
                      child: SizedBox(
                        height: 16,
                        child: LayoutBuilder(
                          builder: (context, c) {
                            final w = c.maxWidth;
                            final riderX = (w * clamped)
                                .clamp(charmSize / 2, math.max(charmSize / 2, w - charmSize / 2))
                                .toDouble();
                            return Stack(
                              clipBehavior: Clip.none,
                              alignment: Alignment.centerLeft,
                              children: [
                                Positioned(
                                  left: 0,
                                  right: 0,
                                  top: 7.4,
                                  height: 1.2,
                                  child: DecoratedBox(
                                    decoration: BoxDecoration(
                                      color: item.isBlocked ? const Color(0x1CE0312B) : const Color(0x1214171F),
                                      borderRadius: BorderRadius.circular(999),
                                    ),
                                  ),
                                ),
                                Positioned(
                                  left: 0,
                                  top: 7.4,
                                  width: riderX,
                                  height: 1.2,
                                  child: DecoratedBox(
                                    decoration: BoxDecoration(
                                      gradient: trailGradient,
                                      borderRadius: BorderRadius.circular(999),
                                    ),
                                  ),
                                ),
                                Positioned(
                                  left: riderX - charmSize / 2,
                                  top: (16 - charmSize) / 2,
                                  child: MiniaturizedActorBadge(
                                    celestial: item.celestial,
                                    size: charmSize,
                                    seed: item.actorSeed,
                                    highlighted: _hovered,
                                    blocked: item.isBlocked,
                                    frozen: widget.frozen,
                                    clock: widget.clock,
                                    subAgentCharm: item.subAgentCharm,
                                    subAgentTone: item.subAgentTone,
                                    subAgentStatus: item.subAgentStatus,
                                    subAgentEphemeral: item.subAgentEphemeral,
                                  ),
                                ),
                              ],
                            );
                          },
                        ),
                      ),
                    ),
                    SizedBox(width: widget.trackPctTrail),
                  ],
                ),
              ],
            );
          },
        ),
      ),
    );
  }
}

/// 日历进程锚点：「接下来」待触发定时例行（左列 40px 时刻与上方行星列齐平，标题线精确落在 X=68，耗时贴右墙 X=W-16）。
class _UpcomingCalendarStrip extends StatelessWidget {
  const _UpcomingCalendarStrip({
    required this.routines,
    required this.leadingColWidth,
    required this.leadingGap,
    required this.rowPaddingH,
    required this.clock,
    required this.frozen,
    required this.onOpenLead,
  });

  final List<DailyRoutineItem> routines;
  final double leadingColWidth;
  final double leadingGap;
  final double rowPaddingH;
  final ValueListenable<double>? clock;
  final bool frozen;
  final ValueChanged<String> onOpenLead;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(top: 8, bottom: 2),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: EdgeInsets.fromLTRB(rowPaddingH, 0, rowPaddingH, 4),
            child: Text(
              tr('接下来 · 今日日程'),
              style: TextStyle(fontSize: 10, fontWeight: FontWeight.w600, letterSpacing: 0.3, color: Color(0x6614171F)),
            ),
          ),
          for (final r in routines.take(3))
            _UpcomingCalendarRow(
              key: ValueKey('upcoming-routine-${r.id}'),
              routine: r,
              leadingColWidth: leadingColWidth,
              leadingGap: leadingGap,
              rowPaddingH: rowPaddingH,
              clock: clock,
              frozen: frozen,
              onTap: r.agentId != null ? () => onOpenLead(r.agentId!) : null,
            ),
        ],
      ),
    );
  }
}

class _UpcomingCalendarRow extends StatefulWidget {
  const _UpcomingCalendarRow({
    super.key,
    required this.routine,
    required this.leadingColWidth,
    required this.leadingGap,
    required this.rowPaddingH,
    required this.clock,
    required this.frozen,
    this.onTap,
  });

  final DailyRoutineItem routine;
  final double leadingColWidth;
  final double leadingGap;
  final double rowPaddingH;
  final ValueListenable<double>? clock;
  final bool frozen;
  final VoidCallback? onTap;

  @override
  State<_UpcomingCalendarRow> createState() => _UpcomingCalendarRowState();
}

class _UpcomingCalendarRowState extends State<_UpcomingCalendarRow> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final r = widget.routine;
    final activeHover = _hovered && widget.onTap != null;
    return MouseRegion(
      cursor: widget.onTap != null ? SystemMouseCursors.click : MouseCursor.defer,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: widget.onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 150),
          curve: Motion.curve,
          padding: EdgeInsets.symmetric(horizontal: widget.rowPaddingH, vertical: 5),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(12),
            color: activeHover ? const Color(0x52FFFFFF) : const Color(0x00FFFFFF),
          ),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.center,
            children: [
              // 严格落在 40px 左轨（X=22..62）
              SizedBox(
                width: widget.leadingColWidth,
                child: AnimatedDefaultTextStyle(
                  duration: const Duration(milliseconds: 150),
                  curve: Motion.curve,
                  style: TextStyle(
                    fontSize: 11.5,
                    fontWeight: FontWeight.w600,
                    color: activeHover ? _ink : _ink2,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                  child: Text(r.timeLabel),
                ),
              ),
              SizedBox(width: widget.leadingGap),
              // 严格从 X=74 起排：淡金竖条 + 裸浮行星 + 日程名
              AnimatedContainer(
                duration: const Duration(milliseconds: 150),
                curve: Motion.curve,
                width: 2.2,
                height: 11,
                decoration: BoxDecoration(
                  color: activeHover ? const Color(0xFFE0A21E) : const Color(0xB3C98E1A),
                  borderRadius: BorderRadius.circular(999),
                ),
              ),
              const SizedBox(width: 8),
              MiniaturizedActorBadge(
                celestial: r.celestial,
                size: 14,
                seed: r.actorSeed,
                highlighted: activeHover,
                frozen: widget.frozen,
                clock: widget.clock,
              ),
              const SizedBox(width: 6),
              Expanded(
                child: Text(
                  r.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(fontSize: 12, fontWeight: FontWeight.w500, color: _ink),
                ),
              ),
              const SizedBox(width: 12),
              // 严格贴齐右墙 X=W-22，字重锁定 w500，悬停 150ms 平滑亮起温润古金色
              AnimatedDefaultTextStyle(
                duration: const Duration(milliseconds: 150),
                curve: Motion.curve,
                style: TextStyle(
                  fontSize: 10.5,
                  fontWeight: FontWeight.w500,
                  color: activeHover ? const Color(0xFFA8710A) : _ink3,
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
                child: Text(r.avgMinutes == null ? '' : formatEtaRemaining(r.avgMinutes!), textAlign: TextAlign.right),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// 底部瑞士网格裸浮待命行：`待命 6` 落左列 X=16..56，全部待命行星光学左缘严格对齐内容主纵轴 X=68，彻底消除中间空洞。
class _SwissStandbyStrip extends StatelessWidget {
  const _SwissStandbyStrip({
    required this.standby,
    required this.leadingColWidth,
    required this.leadingGap,
    required this.rowPaddingH,
    required this.clock,
    required this.frozen,
    required this.onOpenLead,
  });

  final List<TaskSquadGroup> standby;
  final double leadingColWidth;
  final double leadingGap;
  final double rowPaddingH;
  final ValueListenable<double>? clock;
  final bool frozen;
  final ValueChanged<String> onOpenLead;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: EdgeInsets.fromLTRB(rowPaddingH, 8, rowPaddingH, 4),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          SizedBox(
            width: leadingColWidth,
            child: Text(
              tr('待命 {standbyCount}', {'standbyCount': standby.length}),
              style: const TextStyle(
                fontSize: 10.5,
                fontWeight: FontWeight.w500,
                color: _ink3,
                fontFeatures: [FontFeature.tabularFigures()],
              ),
            ),
          ),
          // 芯片自身左留 4px 悬停光晕余量，此处少退 4px 让首颗裸浮行星光学左缘精准落在 X=68。
          SizedBox(width: math.max(0.0, leadingGap - 4.0)),
          Expanded(
            child: Wrap(
              alignment: WrapAlignment.start,
              spacing: 6,
              runSpacing: 4,
              children: [
                for (final g in standby)
                  _BareStandbyPlanetChip(
                    key: ValueKey('standby-squad-${g.leadAgentId}'),
                    group: g,
                    clock: clock,
                    frozen: frozen,
                    onTap: () => onOpenLead(g.leadAgentId),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _BareStandbyPlanetChip extends StatefulWidget {
  const _BareStandbyPlanetChip({
    super.key,
    required this.group,
    required this.clock,
    required this.frozen,
    required this.onTap,
  });

  final TaskSquadGroup group;
  final ValueListenable<double>? clock;
  final bool frozen;
  final VoidCallback onTap;

  @override
  State<_BareStandbyPlanetChip> createState() => _BareStandbyPlanetChipState();
}

class _BareStandbyPlanetChipState extends State<_BareStandbyPlanetChip> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: widget.onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 150),
          curve: Motion.curve,
          padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(999),
            color: _hovered ? const Color(0x52FFFFFF) : const Color(0x00FFFFFF),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              DecoratedBox(
                decoration: widget.group.celestial == CelestialStyle.star
                    ? const BoxDecoration(
                        shape: BoxShape.circle,
                        boxShadow: [BoxShadow(color: Color(0x361B366B), blurRadius: 6, spreadRadius: 0.4)],
                      )
                    : const BoxDecoration(),
                child: MiniaturizedActorBadge(
                  celestial: widget.group.celestial,
                  size: 14,
                  seed: widget.group.actorSeed,
                  highlighted: _hovered,
                  frozen: widget.frozen,
                  clock: widget.clock,
                ),
              ),
              const SizedBox(width: 5),
              AnimatedDefaultTextStyle(
                duration: const Duration(milliseconds: 150),
                curve: Motion.curve,
                style: TextStyle(fontSize: 10.5, fontWeight: FontWeight.w500, color: _hovered ? _ink : _ink2),
                child: Text(widget.group.leadName),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
