// 可爱萌态阴刻石雕卫星绘制器（方向 A，2026-11-27 维护者定）：
//   - 四款具象可爱、轮廓鲜明的文艺复兴白石灰岩 3D 厚切浮雕小件：
//       1. 石弯月（crescent）：外背圆润饱满、两头保留尖角的弯月 + 闭眼浅笑阴刻；
//       2. 胖石星（starlet）：圆鼓五角星 + 小豆眼微笑阴刻；
//       3. 石彗星（comet）：圆滚小石核拖着双簇雕尾 + 小豆眼微笑阴刻；
//       4. 石小云（cloud）：三瓣软萌石雕小云 + 小豆眼微笑阴刻。
//   - 工艺层次：3D 厚切石雕侧边（#8B92A4）+ 柔焦落影 + 暖象牙到冷灰白石正面渐变 + 左上凿光高光缘 + 克制阴刻表情；
//   - 方案 ①（克制统一）：各状态始终保持安静可爱的微笑/弯月睡颜，仅以柔和径向微光（绿=执行中、琥珀=待确认、红=异常）
//     及临时任务兵（ephemeral）的轻透星辉区分状态，绝不花哨抢戏。

import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import '../skin/skin.dart';
import '../skin/skin_art.dart';
import 'sub_agent.dart';

/// 可直接嵌入天穹副轨道、左栏小兵行、右栏大预览与新建弹窗的可爱石雕卫星控件。
class StoneCharm extends StatelessWidget {
  const StoneCharm({
    super.key,
    required this.style,
    required this.size,
    this.tone = StoneCharmTone.stone,
    this.status = SubAgentStatus.idle,
    this.ephemeral = false,
    this.highlighted = false,
    this.seed = 0.0,
  });

  final StoneCharmStyle style;
  final double size;
  final StoneCharmTone tone;
  final SubAgentStatus status;
  final bool ephemeral;
  final bool highlighted;
  final double seed;

  @override
  Widget build(BuildContext context) {
    // 换了主题皮肤时，小兵换成皮肤里的小形象（状态微光照旧）。
    final skin = appSkin.value;
    if (skin != AppSkin.cosmos) {
      return SizedBox.square(
        dimension: size,
        child: Opacity(
          opacity: ephemeral ? 0.85 : 1,
          child: CustomPaint(
            painter: _SkinCharmPainter(
              skin: skin,
              variant: _skinVariant,
              status: status,
              highlighted: highlighted,
              gold: tone == StoneCharmTone.gold,
            ),
          ),
        ),
      );
    }
    return SizedBox.square(
      dimension: size,
      child: CustomPaint(
        painter: _StoneCharmPainter(
          style: style,
          tone: tone,
          status: status,
          ephemeral: ephemeral,
          highlighted: highlighted,
          seed: seed,
        ),
      ),
    );
  }

  /// 小兵在皮肤里用哪个形象：四种卫星形态各对一个（避开太阳那个）。
  int get _skinVariant => const [3, 5, 9, 6][style.index % 4];
}

class _SkinCharmPainter extends CustomPainter {
  const _SkinCharmPainter({
    required this.skin,
    required this.variant,
    required this.status,
    required this.highlighted,
    required this.gold,
  });

  final AppSkin skin;
  final int variant;
  final SubAgentStatus status;
  final bool highlighted;
  final bool gold;

  @override
  void paint(Canvas canvas, Size size) {
    final c = size.center(Offset.zero);
    final r = size.shortestSide * 0.36;
    final aura = switch (status) {
      SubAgentStatus.running => const Color(0xFF63D99B),
      SubAgentStatus.waiting => const Color(0xFFFFC95C),
      SubAgentStatus.failed => const Color(0xFFFF7A72),
      _ => highlighted || gold ? skin.palette.accent : null,
    };
    if (aura != null) {
      canvas.drawCircle(
        c,
        r * 1.25,
        Paint()
          ..color = aura.withValues(alpha: highlighted ? 0.5 : 0.35)
          ..maskFilter = MaskFilter.blur(BlurStyle.normal, r * 0.3),
      );
    }
    paintSkinFigure(canvas, c, r, skin, variant);
  }

  @override
  bool shouldRepaint(_SkinCharmPainter old) =>
      old.skin != skin ||
      old.variant != variant ||
      old.status != status ||
      old.highlighted != highlighted ||
      old.gold != gold;
}

class _StoneCharmPainter extends CustomPainter {
  const _StoneCharmPainter({
    required this.style,
    required this.tone,
    required this.status,
    required this.ephemeral,
    required this.highlighted,
    required this.seed,
  });

  final StoneCharmStyle style;
  final StoneCharmTone tone;
  final SubAgentStatus status;
  final bool ephemeral;
  final bool highlighted;
  final double seed;

  // 白石色板：暖象牙白石灰岩浮雕
  static const _stoneLight = Color(0xFFFFFCF2);
  static const _stoneMid = Color(0xFFE8E0CF);
  static const _stoneCool = Color(0xFFB9BECC);
  static const _stoneSide = Color(0xFF8B92A4);
  static const _stoneRim = Color(0x9E485066);
  static const _stoneFace = Color(0xFF5C6478);
  static const _stoneBevel = Color(0xC7FFFFFF);

  // 鎏金色板：文艺复兴古法鎏金浮雕（温润香槟金高光 + 复古金箔主体 + 暖青铜背光与厚边）
  static const _goldLight = Color(0xFFFFF7D4);
  static const _goldMid = Color(0xFFF0C667);
  static const _goldCool = Color(0xFFC78E32);
  static const _goldSide = Color(0xFF93621E);
  static const _goldRim = Color(0xB35E3A0E);
  static const _goldFace = Color(0xFF5D3A12);
  static const _goldBevel = Color(0xD9FFFBE6);

  static const _stoneDrop = Color(0x6B0B1430);

  bool get _isGold => tone == StoneCharmTone.gold;

  Color? get _auraColor => switch (status) {
    SubAgentStatus.running => const Color(0xFF63D99B),
    SubAgentStatus.waiting => const Color(0xFFFFC95C),
    SubAgentStatus.failed => const Color(0xFFFF7A72),
    _ => highlighted ? (_isGold ? const Color(0xFFFFE59E) : const Color(0xFFFFF4D6)) : null,
  };

  @override
  void paint(Canvas canvas, Size size) {
    final c = size.center(Offset.zero);
    final r = size.shortestSide * 0.40;
    final depth = math.max(1.2, r * 0.16);
    final opacity = ephemeral ? 0.85 : 1.0;

    // 1. 柔和底光 / 状态微光（无硬圆边，纯径向淡出）
    final aura = _auraColor;
    final defaultGlow = _isGold ? const Color(0xFFFFE59E) : const Color(0xFFFFF4D6);
    final glowColor = aura ?? (ephemeral ? const Color(0xFFCDE2FF) : defaultGlow);
    final glowStrength = highlighted
        ? 0.42
        : aura != null
        ? 0.30
        : ephemeral
        ? 0.24
        : (_isGold ? 0.24 : 0.18);
    final glowR = r * (highlighted ? 1.48 : 1.32);
    canvas.drawRect(
      Rect.fromCircle(center: c, radius: glowR),
      Paint()
        ..shader = ui.Gradient.radial(
          c,
          glowR,
          [glowColor.withValues(alpha: glowStrength), glowColor.withValues(alpha: 0)],
          const [0.12, 1.0],
        ),
    );

    if (opacity < 0.99) {
      canvas.saveLayer(Offset.zero & size, Paint()..color = Color.fromRGBO(255, 255, 255, opacity));
    }

    // 2. 构建具象可爱的石雕剪影路径
    final path = switch (style) {
      StoneCharmStyle.crescent => _crescentPath(c, r),
      StoneCharmStyle.starlet => _star5Path(c, r),
      StoneCharmStyle.comet => _cometPath(c, r),
      StoneCharmStyle.cloud => _cloudPath(c, r),
    };

    // 3. 浮雕落影（向右下偏，衬出蓝天与浅玻璃上的体积感）
    canvas.save();
    canvas.translate(depth * 0.75, depth * 1.25);
    canvas.drawPath(
      path,
      Paint()
        ..color = _stoneDrop
        ..maskFilter = MaskFilter.blur(BlurStyle.normal, math.max(0.8, r * 0.11)),
    );
    canvas.restore();

    // 4. 3D 厚切石雕侧壁（实体雕塑感核心层）
    canvas.save();
    canvas.translate(depth * 0.35, depth * 0.72);
    canvas.drawPath(path, Paint()..color = _isGold ? _goldSide : _stoneSide);
    canvas.restore();

    // 5. 石雕正面渐变填充（白石 / 鎏金）
    canvas.drawPath(
      path,
      Paint()
        ..shader = ui.Gradient.radial(
          c + Offset(-r * 0.35, -r * 0.42),
          r * 1.45,
          _isGold ? const [_goldLight, _goldMid, _goldCool] : const [_stoneLight, _stoneMid, _stoneCool],
          const [0.0, 0.52, 1.0],
        ),
    );

    // 6. 正面内部雕刻细节（裁在轮廓内：左上高光斜边 + 极克制阴刻小表情）
    canvas.save();
    canvas.clipPath(path);

    // 左上凿磨高光倒角缘
    canvas.save();
    canvas.translate(-depth * 0.25, -depth * 0.25);
    canvas.drawPath(
      path,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = math.max(1.0, r * 0.11)
        ..strokeJoin = StrokeJoin.round
        ..color = _isGold ? _goldBevel : _stoneBevel,
    );
    canvas.restore();

    // 方案 ①：克制统一的阴刻小表情（不涂彩色五官，远看干净、近看软萌有灵气）
    _paintCarvedFace(canvas, c, r);

    canvas.restore();

    // 7. 清晰阴刻外缘描边
    canvas.drawPath(
      path,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = (r * 0.068).clamp(0.75, 1.4)
        ..strokeJoin = StrokeJoin.round
        ..strokeCap = StrokeCap.round
        ..color = highlighted
            ? (_isGold ? const Color(0xD9FFF6D6) : const Color(0xCCFFFDF6))
            : (_isGold ? _goldRim : _stoneRim),
    );

    if (opacity < 0.99) {
      canvas.restore();
    }
  }

  void _paintCarvedFace(Canvas canvas, Offset c, double r) {
    final faceColor = _isGold ? _goldFace : _stoneFace;
    final strokePaint = Paint()
      ..style = PaintingStyle.stroke
      ..color = faceColor
      ..strokeCap = StrokeCap.round
      ..strokeWidth = (r * 0.088).clamp(0.85, 2.3);
    final fillPaint = Paint()
      ..style = PaintingStyle.fill
      ..color = faceColor;

    switch (style) {
      case StoneCharmStyle.crescent:
        // 弯月闭眼微笑阴刻
        final fx = c.dx - r * 0.34;
        final fy = c.dy + r * 0.04;
        canvas.drawArc(
          Rect.fromCircle(center: Offset(fx, fy), radius: r * 0.12),
          0.15 * math.pi,
          0.70 * math.pi,
          false,
          strokePaint,
        );
        canvas.drawArc(
          Rect.fromCircle(center: Offset(fx + r * 0.09, fy + r * 0.22), radius: r * 0.08),
          0.10 * math.pi,
          0.65 * math.pi,
          false,
          strokePaint,
        );
      case StoneCharmStyle.starlet:
        // 胖胖五角星：小豆眼 + 轻盈弯弯笑弧
        final eyeR = (r * 0.078).clamp(0.75, 2.2);
        canvas.drawCircle(Offset(c.dx - r * 0.17, c.dy + r * 0.02), eyeR, fillPaint);
        canvas.drawCircle(Offset(c.dx + r * 0.17, c.dy + r * 0.02), eyeR, fillPaint);
        canvas.drawArc(
          Rect.fromCircle(center: Offset(c.dx, c.dy + r * 0.11), radius: r * 0.11),
          0.18 * math.pi,
          0.64 * math.pi,
          false,
          strokePaint,
        );
      case StoneCharmStyle.comet:
        // 石雕小彗星：圆润石核上的开心小豆眼 + 浅笑
        final hx = c.dx - r * 0.30;
        final hy = c.dy + r * 0.18;
        final eyeR = (r * 0.072).clamp(0.72, 2.1);
        canvas.drawCircle(Offset(hx - r * 0.14, hy - r * 0.04), eyeR, fillPaint);
        canvas.drawCircle(Offset(hx + r * 0.12, hy - r * 0.04), eyeR, fillPaint);
        canvas.drawArc(
          Rect.fromCircle(center: Offset(hx - r * 0.01, hy + r * 0.06), radius: r * 0.09),
          0.15 * math.pi,
          0.70 * math.pi,
          false,
          strokePaint,
        );
      case StoneCharmStyle.cloud:
        // 石雕小云星：软萌小豆眼 + 温柔微笑
        final eyeR = (r * 0.072).clamp(0.72, 2.1);
        canvas.drawCircle(Offset(c.dx - r * 0.20, c.dy + r * 0.08), eyeR, fillPaint);
        canvas.drawCircle(Offset(c.dx + r * 0.20, c.dy + r * 0.08), eyeR, fillPaint);
        canvas.drawArc(
          Rect.fromCircle(center: Offset(c.dx, c.dy + r * 0.15), radius: r * 0.10),
          0.15 * math.pi,
          0.70 * math.pi,
          false,
          strokePaint,
        );
    }
  }

  /// 饱满尖角石雕弯月（第一版预览图 A 原汁原味曲线：圆润外背 + 两头干净尖角）。
  Path _crescentPath(Offset c, double r) {
    final p = Path();
    const startAngle = 0.35;
    const sweepAngle = math.pi * 2 - 1.20; // 从 0.35 顺时针扫到 2π - 0.85
    p.arcTo(Rect.fromCircle(center: c, radius: r * 0.86), startAngle, sweepAngle, true);
    p.quadraticBezierTo(c.dx + r * 0.42, c.dy - r * 0.44, c.dx + r * 0.14, c.dy - r * 0.16);
    p.quadraticBezierTo(c.dx - r * 0.08, c.dy + r * 0.12, c.dx + r * 0.25, c.dy + r * 0.36);
    p.quadraticBezierTo(
      c.dx + r * 0.56,
      c.dy + r * 0.46,
      c.dx + math.cos(startAngle) * r * 0.86,
      c.dy + math.sin(startAngle) * r * 0.86,
    );
    p.close();
    return p;
  }

  /// 胖胖圆角五角石雕星（5 角饱满立体，比细四角星更可爱具象）。
  Path _star5Path(Offset c, double r) {
    const pts = 5;
    final outer = r * 0.94;
    final inner = r * 0.50;
    final verts = <Offset>[];
    for (var i = 0; i < pts * 2; i++) {
      final a = -math.pi / 2 + i * math.pi / pts;
      final rad = i.isEven ? outer : inner;
      verts.add(c + Offset(math.cos(a) * rad, math.sin(a) * rad));
    }
    final p = Path();
    for (var i = 0; i < verts.length; i++) {
      final prev = verts[(i - 1 + verts.length) % verts.length];
      final curr = verts[i];
      final next = verts[(i + 1) % verts.length];
      final k = i.isEven ? 0.28 : 0.24;
      final p1 = Offset.lerp(curr, prev, k)!;
      final p2 = Offset.lerp(curr, next, k)!;
      if (i == 0) {
        p.moveTo(p1.dx, p1.dy);
      } else {
        p.lineTo(p1.dx, p1.dy);
      }
      p.quadraticBezierTo(curr.dx, curr.dy, p2.dx, p2.dy);
    }
    p.close();
    return p;
  }

  /// 石雕小彗星（左下圆润石球头部 + 向右上扬起的双簇雕尾，自带跑腿小兵灵动感）。
  Path _cometPath(Offset c, double r) {
    final p = Path();
    p.moveTo(c.dx - r * 0.25, c.dy + r * 0.72);
    p.cubicTo(c.dx - r * 0.88, c.dy + r * 0.65, c.dx - r * 0.92, c.dy - r * 0.22, c.dx - r * 0.30, c.dy - r * 0.38);
    p.cubicTo(c.dx + r * 0.12, c.dy - r * 0.50, c.dx + r * 0.45, c.dy - r * 0.85, c.dx + r * 0.88, c.dy - r * 0.80);
    p.quadraticBezierTo(c.dx + r * 0.62, c.dy - r * 0.38, c.dx + r * 0.45, c.dy - r * 0.24);
    p.quadraticBezierTo(c.dx + r * 0.78, c.dy - r * 0.24, c.dx + r * 0.92, c.dy - r * 0.12);
    p.cubicTo(c.dx + r * 0.52, c.dy + r * 0.22, c.dx + r * 0.34, c.dy + r * 0.76, c.dx - r * 0.25, c.dy + r * 0.72);
    p.close();
    return p;
  }

  /// 石雕小云星（软萌三瓣圆润浮雕小云）。
  Path _cloudPath(Offset c, double r) {
    final p = Path();
    p.moveTo(c.dx - r * 0.58, c.dy + r * 0.48);
    p.cubicTo(c.dx - r * 0.98, c.dy + r * 0.48, c.dx - r * 0.98, c.dy - r * 0.14, c.dx - r * 0.50, c.dy - r * 0.18);
    p.cubicTo(c.dx - r * 0.44, c.dy - r * 0.78, c.dx + r * 0.36, c.dy - r * 0.78, c.dx + r * 0.44, c.dy - r * 0.20);
    p.cubicTo(c.dx + r * 0.98, c.dy - r * 0.18, c.dx + r * 0.98, c.dy + r * 0.48, c.dx + r * 0.54, c.dy + r * 0.48);
    p.close();
    return p;
  }

  @override
  bool shouldRepaint(_StoneCharmPainter old) =>
      old.style != style ||
      old.tone != tone ||
      old.status != status ||
      old.ephemeral != ephemeral ||
      old.highlighted != highlighted ||
      old.seed != seed;
}
