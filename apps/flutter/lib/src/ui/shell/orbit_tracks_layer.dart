// 三条固定通用轨道的离屏金线烘焙绘制、拖拽磁吸高亮与边缘容量徽章（从 desktop_shell.dart 拆出，保持外壳整洁）。

import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import '../../l10n/l10n.dart';
import 'orbit.dart';
import 'tokens.dart';

/// 按下星球后尚未超过拖拽阈值前的暂存信息（区分点击与拖拽）。
class PendingPlanetDrag {
  const PendingPlanetDrag({
    required this.agentId,
    required this.originTrackId,
    required this.startGlobal,
    required this.grabOffset,
    required this.startScale,
  });

  final String agentId;
  final int originTrackId;
  final Offset startGlobal;
  final Offset grabOffset;
  final double startScale;
}

/// 拖拽换轨进行中的实时状态（用于跟手绘制、轨道磁吸高亮与环边缘容量预览）。
class OrbitDragState {
  const OrbitDragState({
    required this.agentId,
    required this.originTrackId,
    required this.grabOffset,
    required this.fallbackScale,
    required this.visualCenter,
    required this.visualScale,
    required this.snap,
    required this.preview,
  });

  final String agentId;
  final int originTrackId;
  final Offset grabOffset;
  final double fallbackScale;
  final Offset visualCenter;
  final double visualScale;
  final OrbitSnapTarget snap;

  /// 当磁吸到新环时预演的落位结果（用来展示 `2/3 → 3/3` / `3/3 · 替换` 及标出将被挤出的星球）。
  final OrbitDropOutcome? preview;
}

/// Impeller 不会自动把 RepaintBoundary 里的约 950 次矢量线段/圆点光栅化缓存，平时 20fps 公转若每帧重放矢量指令，
/// 会带来可观的 CPU 路径细分与 GPU 绘制提交开销。
/// 这里把静态金线 + 星点按外环实际包围盒以 Retina 1:1 烘焙成一张 ui.Image，只在窗口缩放或拖拽高亮环切换时重烘，
/// 平时每帧只执行 1 次贴图绘制；拖拽时的磁吸落点微光环仍以 3 个圆实时叠加绘制。
class CachedOrbitTracks extends StatefulWidget {
  const CachedOrbitTracks({
    super.key,
    required this.orbit,
    this.dragActive = false,
    this.highlightedTrackId,
    this.snapPoint,
  });

  final OrbitGeometry orbit;
  final bool dragActive;
  final int? highlightedTrackId;
  final Offset? snapPoint;

  @override
  State<CachedOrbitTracks> createState() => _CachedOrbitTracksState();
}

class _CachedOrbitTracksState extends State<CachedOrbitTracks> {
  final _cache = _OrbitTracksCache();

  @override
  void dispose() {
    _cache.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return CustomPaint(
      painter: _OrbitTracksPainter(
        cache: _cache,
        dpr: MediaQuery.devicePixelRatioOf(context),
        orbit: widget.orbit,
        dragActive: widget.dragActive,
        highlightedTrackId: widget.highlightedTrackId,
        snapPoint: widget.snapPoint,
      ),
    );
  }
}

class _OrbitTracksCache {
  ui.Image? image;
  Rect bounds = Rect.zero;
  Size _stageSize = Size.zero;
  double _dpr = 0;
  OrbitGeometry? _orbit;
  bool _dragActive = false;
  int? _highlightedTrackId;

  ui.Image? ensure({
    required Size stageSize,
    required double dpr,
    required OrbitGeometry orbit,
    required bool dragActive,
    required int? highlightedTrackId,
  }) {
    if (stageSize.isEmpty || dpr <= 0) return null;
    final existing = image;
    if (existing != null &&
        _stageSize == stageSize &&
        _dpr == dpr &&
        _orbit == orbit &&
        _dragActive == dragActive &&
        _highlightedTrackId == highlightedTrackId) {
      return existing;
    }

    // 按三条环的真实投影外接框紧致裁出烘焙区域（留足 12px 柔光边距），比整屏缓存省约 65% 显存与填充带宽。
    var minX = double.infinity;
    var minY = double.infinity;
    var maxX = double.negativeInfinity;
    var maxY = double.negativeInfinity;
    for (final track in OrbitTrack.all) {
      for (var i = 0; i < 64; i++) {
        final p = OrbitPose.projectTrack(orbit, track, (i / 64) * math.pi * 2).position;
        if (p.dx < minX) minX = p.dx;
        if (p.dy < minY) minY = p.dy;
        if (p.dx > maxX) maxX = p.dx;
        if (p.dy > maxY) maxY = p.dy;
      }
    }
    const pad = 12.0;
    final left = (minX - pad).clamp(0.0, stageSize.width).floorToDouble();
    final top = (minY - pad).clamp(0.0, stageSize.height).floorToDouble();
    final right = (maxX + pad).clamp(left, stageSize.width).ceilToDouble();
    final bottom = (maxY + pad).clamp(top, stageSize.height).ceilToDouble();
    final rect = Rect.fromLTRB(left, top, right, bottom);
    if (rect.isEmpty) return null;

    final pw = (rect.width * dpr).ceil().clamp(1, 8192);
    final ph = (rect.height * dpr).ceil().clamp(1, 8192);
    final recorder = ui.PictureRecorder();
    final canvas = Canvas(recorder);
    canvas
      ..scale(dpr, dpr)
      ..translate(-rect.left, -rect.top);
    _OrbitTracksPainter.paintTracks(canvas, orbit, dragActive: dragActive, highlightedTrackId: highlightedTrackId);
    final picture = recorder.endRecording();
    final next = picture.toImageSync(pw, ph);
    picture.dispose();

    existing?.dispose();
    image = next;
    bounds = Rect.fromLTWH(rect.left, rect.top, pw / dpr, ph / dpr);
    _stageSize = stageSize;
    _dpr = dpr;
    _orbit = orbit;
    _dragActive = dragActive;
    _highlightedTrackId = highlightedTrackId;
    return next;
  }

  void dispose() {
    image?.dispose();
    image = null;
  }
}

/// 文艺复兴金箔细线 + 星点轨道（三条固定通用轨道，对应内环 3 / 中环 4 / 外环 7），和星球走完全相同的微倾纵深椭圆：
/// 整层画在太阳与全部行星后面（球永远在线前面，不会被金线切过球脸）；金丝线本身仍按 3D 深度近实远淡、近粗远细。
/// 当用户拖拽星球时，三条环整体微亮，进入磁吸区的目标环点亮暖金高光并在落点处绘制磁吸光环。
class _OrbitTracksPainter extends CustomPainter {
  const _OrbitTracksPainter({
    required this.cache,
    required this.dpr,
    required this.orbit,
    this.dragActive = false,
    this.highlightedTrackId,
    this.snapPoint,
  });

  final _OrbitTracksCache cache;
  final double dpr;
  final OrbitGeometry orbit;
  final bool dragActive;
  final int? highlightedTrackId;
  final Offset? snapPoint;

  static void paintTracks(Canvas canvas, OrbitGeometry orbit, {required bool dragActive, int? highlightedTrackId}) {
    final haloPaint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeCap = StrokeCap.round;
    final linePaint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeCap = StrokeCap.round;
    final dotPaint = Paint()..style = PaintingStyle.fill;

    for (var rIdx = 0; rIdx < OrbitTrack.all.length; rIdx++) {
      final track = OrbitTrack.all[rIdx];
      final b = orbit.radiusFor(track.frac);
      final tier = 1.0 - rIdx * 0.09;
      final isHit = highlightedTrackId == track.id;
      final boost = isHit ? 1.95 : (dragActive ? 1.28 : 1.0);
      final widthBoost = isHit ? 1.55 : (dragActive ? 1.12 : 1.0);

      // 1. 连续闭合细金丝线（按深度分段调粗细与透明度：近处暖金清晰，远处收细变淡融进天色）
      const segs = 128;
      var prev = OrbitPose.projectTrack(orbit, track, 0);
      for (var i = 1; i <= segs; i++) {
        final ecc = (i / segs) * math.pi * 2;
        final cur = OrbitPose.projectTrack(orbit, track, ecc);
        final k = (prev.scale + cur.scale) * 0.5;
        final haze = (prev.haze + cur.haze) * 0.5;
        final near = ((k - 0.68) / 0.75).clamp(0.0, 1.0);
        final depthVis = 0.45 + 0.55 * near;

        // 外层极淡暖金柔光（保证在下方浅蓝/白云处依然能隐约看见金线；磁吸命中时柔光加宽）
        haloPaint
          ..strokeWidth = (isHit ? 5.2 : 2.6) * (0.65 + 0.35 * near)
          ..color = (isHit ? const Color(0xFFFFD878) : const Color(0xFFD4A246)).withValues(
            alpha: (0.16 * tier * depthVis * boost).clamp(0.0, 0.62),
          );
        canvas.drawLine(prev.position, cur.position, haloPaint);

        // 内层纤细金箔线
        linePaint
          ..strokeWidth = (0.85 + 0.45 * near) * widthBoost
          ..color = Color.lerp(
            isHit ? const Color(0xFFFFF8DF) : const Color(0xFFFFEEBD),
            const Color(0xFFE7CC8E),
            isHit ? haze * 0.35 : haze,
          )!.withValues(alpha: (0.36 * tier * depthVis * boost).clamp(0.0, 0.92));
        canvas.drawLine(prev.position, cur.position, linePaint);

        prev = cur;
      }

      // 2. 沿金线点缀细碎金点（近大亮、远小淡）
      final dotSteps = (b * 0.16).round().clamp(28, 72);
      final baseR = (rIdx == 0 ? 1.15 : 1.0) * (isHit ? 1.25 : 1.0);
      for (var i = 0; i < dotSteps; i++) {
        final ecc = (i / dotSteps) * math.pi * 2;
        final pose = OrbitPose.projectTrack(orbit, track, ecc);
        final k = pose.scale;
        final near = ((k - 0.68) / 0.75).clamp(0.0, 1.0);
        dotPaint.color = const Color(0xFFFFF1C6)
            .withValues(alpha: (0.46 * tier * (0.42 + 0.58 * near) * boost).clamp(0.0, 0.95));
        canvas.drawCircle(pose.position, baseR * k, dotPaint);
      }
    }
  }

  @override
  void paint(Canvas canvas, Size size) {
    final img = cache.ensure(
      stageSize: size,
      dpr: dpr,
      orbit: orbit,
      dragActive: dragActive,
      highlightedTrackId: highlightedTrackId,
    );
    if (img != null) {
      canvas.drawImageRect(
        img,
        Rect.fromLTWH(0, 0, img.width.toDouble(), img.height.toDouble()),
        cache.bounds,
        Paint()..filterQuality = FilterQuality.none,
      );
    }

    // 3. 磁吸落点微光环（清楚标示松手吸附在轨道上的位置，仅拖拽吸附时实时画 3 个圆）
    if (snapPoint != null) {
      final p = snapPoint!;
      canvas.drawCircle(
        p,
        16,
        Paint()
          ..style = PaintingStyle.fill
          ..color = const Color(0x38FFE7A0),
      );
      canvas.drawCircle(
        p,
        11,
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.6
          ..color = const Color(0xE0FFF4CC),
      );
      canvas.drawCircle(
        p,
        3.2,
        Paint()
          ..style = PaintingStyle.fill
          ..color = const Color(0xFFFFFAF0),
      );
    }
  }

  @override
  bool shouldRepaint(_OrbitTracksPainter old) =>
      old.cache != cache ||
      old.dpr != dpr ||
      old.orbit != orbit ||
      old.dragActive != dragActive ||
      old.highlightedTrackId != highlightedTrackId ||
      old.snapPoint != snapPoint;
}

/// 拖拽星球时浮现在三条轨道边缘的容量徽章（方案 2A：平时完全隐藏，拖动时淡入显示 `1/3`、`2/3`、`3/3` / `x/4` / `x/7`）。
class OrbitCapacityBadges extends StatelessWidget {
  const OrbitCapacityBadges({
    super.key,
    required this.orbit,
    required this.stageWidth,
    required this.layout,
    required this.drag,
    this.rightSafeInset = 0.0,
  });

  final OrbitGeometry orbit;
  final double stageWidth;
  final OrbitLayout layout;
  final OrbitDragState? drag;
  final double rightSafeInset;

  @override
  Widget build(BuildContext context) {
    final active = drag != null;
    final snappedId = (drag != null && drag!.snap.snapped) ? drag!.snap.track.id : null;
    final previewLayout = drag?.preview?.layout;
    final evictedCount = drag?.preview == null ? 0 : drag!.preview!.changes.where((c) => c.evicted).length;

    final rightMargin = math.max(12.0, rightSafeInset + 8.0);
    final placements = [
      for (final track in OrbitTrack.all)
        () {
          final anchor = OrbitPose.badgeAnchor(orbit, track);
          final isTarget = snappedId == track.id;
          final pinRight = anchor.dx + 12 + 176 > stageWidth - rightMargin;
          final estW = isTarget ? 168.0 : 96.0;
          final estLeft = pinRight ? (stageWidth - rightMargin - estW) : math.max(12.0, anchor.dx + 12);
          return _BadgePlacement(
            track: track,
            left: pinRight ? null : math.max(12.0, anchor.dx + 12),
            right: pinRight ? rightMargin : null,
            estLeft: estLeft,
            estRight: estLeft + estW,
            top: math.max(12.0, anchor.dy - 14),
            isTarget: isTarget,
          );
        }(),
    ]..sort((a, b) => a.top.compareTo(b.top));

    // 窄横屏下外环右锚与内环常处相近高度，若横向范围重叠则按至少 32px 纵距顺次避让，杜绝徽章互压。
    const minVerticalGap = 32.0;
    for (var i = 0; i < placements.length; i++) {
      for (var j = 0; j < i; j++) {
        final upper = placements[j];
        final lower = placements[i];
        final horizOverlap = upper.estLeft < lower.estRight + 6 && lower.estLeft < upper.estRight + 6;
        if (horizOverlap && lower.top - upper.top < minVerticalGap) {
          lower.top = upper.top + minVerticalGap;
        }
      }
    }

    // 激活磁吸的目标环徽章最后绘制，确保层级置顶。
    final ordered = [
      for (final p in placements)
        if (!p.isTarget) p,
      for (final p in placements)
        if (p.isTarget) p,
    ];

    return AnimatedOpacity(
      duration: Motion.fast,
      curve: Motion.curve,
      opacity: active ? 1.0 : 0.0,
      child: Stack(
        children: [
          for (final p in ordered)
            () {
              final track = p.track;
              final isTarget = p.isTarget;
              final isOrigin = drag?.originTrackId == track.id;
              final curCount = layout.countOf(track.id);
              final nextCount = previewLayout?.countOf(track.id) ?? curCount;
              final willReplace = isTarget && !isOrigin && curCount >= track.capacity && evictedCount > 0;
              final willAdd = isTarget && !isOrigin && !willReplace && nextCount != curCount;

              final countText = willAdd
                  ? '$curCount/${track.capacity} → $nextCount/${track.capacity}'
                  : '$curCount/${track.capacity}';
              final tag = isTarget
                  ? (isOrigin
                        ? tr('当前')
                        : willReplace
                        ? tr('替换')
                        : tr('吸附'))
                  : null;

              return Positioned(
                key: ValueKey('orbit-badge-${track.id}'),
                left: p.left,
                right: p.right,
                top: p.top,
                child: AnimatedScale(
                  duration: Motion.fast,
                  scale: isTarget ? 1.06 : 0.96,
                  child: Container(
                    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
                    decoration: BoxDecoration(
                      color: isTarget
                          ? (willReplace ? const Color(0xCC5A3310) : const Color(0xCC24355E))
                          : const Color(0x9E162242),
                      borderRadius: BorderRadius.circular(999),
                      border: Border.all(
                        color: isTarget
                            ? (willReplace ? const Color(0xE6FFD17A) : const Color(0xEBFFEAB0))
                            : const Color(0x5CEAD7A6),
                        width: isTarget ? 1.15 : 0.75,
                      ),
                      boxShadow: const [BoxShadow(color: Color(0x45081228), blurRadius: 12, offset: Offset(0, 4))],
                    ),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Container(
                          width: 6,
                          height: 6,
                          decoration: BoxDecoration(
                            shape: BoxShape.circle,
                            color: isTarget
                                ? (willReplace ? const Color(0xFFFFC75F) : const Color(0xFFFFEEB4))
                                : const Color(0xB8F5DFAA),
                          ),
                        ),
                        const SizedBox(width: 6),
                        Text(
                          '${track.label} $countText',
                          style: TextStyle(
                            fontSize: 11.5,
                            fontWeight: isTarget ? FontWeight.w600 : FontWeight.w500,
                            fontFeatures: const [ui.FontFeature.tabularFigures()],
                            color: isTarget ? const Color(0xFFFFFCF0) : const Color(0xE0F2E8CF),
                            height: 1.1,
                          ),
                        ),
                        if (tag != null) ...[
                          const SizedBox(width: 5),
                          Text(
                            tag,
                            style: TextStyle(
                              fontSize: 10.5,
                              fontWeight: FontWeight.w600,
                              color: willReplace ? const Color(0xFFFFD37C) : const Color(0xFFFFE7A6),
                              height: 1.1,
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                ),
              );
            }(),
        ],
      ),
    );
  }
}

class _BadgePlacement {
  _BadgePlacement({
    required this.track,
    required this.left,
    required this.right,
    required this.estLeft,
    required this.estRight,
    required this.top,
    required this.isTarget,
  });

  final OrbitTrack track;
  final double? left;
  final double? right;
  final double estLeft;
  final double estRight;
  double top;
  final bool isTarget;
}
