// 主题皮肤的背景和形象（skin.dart 的说明）。全部用 Canvas 程序画，不用图片、字体图标或任何现成美术。
//
// 背景：画一次就不动（RepaintBoundary 缓存），不开定时器，比天穹的着色器还省电。
// 形象：每个员工一个，按天体形态编号（0 太阳 .. 9 恒星）挑样子；跟着共享时钟轻轻上下浮，选中时变亮放大。
// 画形象时先把坐标缩放成半径 1 的单位圆，各种形状都按单位坐标写。

import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'skin.dart';

/// 皮肤的背景，铺满窗口。
class SkinBackdrop extends StatelessWidget {
  const SkinBackdrop({super.key, required this.skin});

  final AppSkin skin;

  @override
  Widget build(BuildContext context) {
    return RepaintBoundary(
      child: CustomPaint(painter: SkinBackdropPainter(skin), size: Size.infinite),
    );
  }
}

class SkinBackdropPainter extends CustomPainter {
  const SkinBackdropPainter(this.skin);

  final AppSkin skin;

  @override
  void paint(Canvas canvas, Size size) {
    final rect = Offset.zero & size;
    final p = skin.palette;
    canvas.drawRect(
      rect,
      Paint()
        ..shader = LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: p.sky,
        ).createShader(rect),
    );
    final rnd = math.Random(7);
    switch (skin) {
      case AppSkin.cosmos:
        break;
      case AppSkin.notes:
        _notes(canvas, size, rnd, p);
      case AppSkin.robots:
        _robots(canvas, size, rnd, p);
      case AppSkin.tarot:
        _tarot(canvas, size, rnd, p);
      case AppSkin.anime:
        _anime(canvas, size, rnd, p);
      case AppSkin.myth:
        _myth(canvas, size, rnd, p);
    }
  }

  @override
  bool shouldRepaint(SkinBackdropPainter old) => old.skin != skin;
}

// ---------- 背景 ----------

void _sparkle(Canvas c, Offset o, double r, Paint paint) {
  final path = Path()
    ..moveTo(o.dx, o.dy - r)
    ..quadraticBezierTo(o.dx, o.dy, o.dx + r, o.dy)
    ..quadraticBezierTo(o.dx, o.dy, o.dx, o.dy + r)
    ..quadraticBezierTo(o.dx, o.dy, o.dx - r, o.dy)
    ..quadraticBezierTo(o.dx, o.dy, o.dx, o.dy - r)
    ..close();
  c.drawPath(path, paint);
}

/// 音符：几组起伏的五线谱横过天空，上面飘着小音符，四处有亮点。
void _notes(Canvas c, Size s, math.Random rnd, SkinPalette p) {
  final staff = Paint()
    ..style = PaintingStyle.stroke
    ..strokeWidth = 1
    ..color = p.accent.withValues(alpha: 0.16);
  final bands = [0.18, 0.52, 0.84];
  for (var b = 0; b < bands.length; b++) {
    final y0 = s.height * bands[b];
    final amp = s.height * 0.05;
    final phase = b * 1.7;
    double yAt(double x, int line) => y0 + line * 9 + math.sin(x / s.width * math.pi * 2 + phase) * amp;
    for (var line = 0; line < 5; line++) {
      final path = Path()..moveTo(0, yAt(0, line));
      for (var x = 8.0; x <= s.width + 8; x += 8) {
        path.lineTo(x, yAt(x, line));
      }
      c.drawPath(path, staff);
    }
    // 谱上的小音符。
    final count = (s.width / 90).round().clamp(4, 24);
    for (var i = 0; i < count; i++) {
      final x = (i + 0.3 + rnd.nextDouble() * 0.4) * s.width / count;
      final line = rnd.nextInt(5);
      final o = Offset(x, yAt(x, line) - 4);
      final color = p.inks[rnd.nextInt(p.inks.length)].withValues(alpha: 0.42);
      c.save();
      c.translate(o.dx, o.dy);
      c.scale(14);
      _noteGlyph(c, rnd.nextInt(4), color, 0.07);
      c.restore();
    }
  }
  final dot = Paint();
  for (var i = 0; i < 90; i++) {
    dot.color = Colors.white.withValues(alpha: 0.15 + rnd.nextDouble() * 0.35);
    c.drawCircle(Offset(rnd.nextDouble() * s.width, rnd.nextDouble() * s.height), 0.6 + rnd.nextDouble() * 1.2, dot);
  }
  final spark = Paint()..color = p.accent.withValues(alpha: 0.5);
  for (var i = 0; i < 10; i++) {
    _sparkle(c, Offset(rnd.nextDouble() * s.width, rnd.nextDouble() * s.height), 3 + rnd.nextDouble() * 4, spark);
  }
}

/// 小机器人：蓝图格子，上面走着电路线和亮着的焊点，角落里转着齿轮。
void _robots(Canvas c, Size s, math.Random rnd, SkinPalette p) {
  final grid = Paint()
    ..strokeWidth = 1
    ..color = p.accent.withValues(alpha: 0.06);
  const step = 28.0;
  for (var x = 0.0; x < s.width; x += step) {
    c.drawLine(Offset(x, 0), Offset(x, s.height), grid);
  }
  for (var y = 0.0; y < s.height; y += step) {
    c.drawLine(Offset(0, y), Offset(s.width, y), grid);
  }
  final trace = Paint()
    ..style = PaintingStyle.stroke
    ..strokeWidth = 1.6
    ..strokeJoin = StrokeJoin.round
    ..color = p.accent.withValues(alpha: 0.22);
  final pad = Paint()..color = p.accent.withValues(alpha: 0.55);
  final glow = Paint()
    ..color = p.accent.withValues(alpha: 0.18)
    ..maskFilter = const MaskFilter.blur(BlurStyle.normal, 4);
  final traces = (s.width * s.height / 26000).round().clamp(10, 60);
  for (var i = 0; i < traces; i++) {
    var x = (rnd.nextInt((s.width / step).ceil()) * step);
    var y = (rnd.nextInt((s.height / step).ceil()) * step);
    final path = Path()..moveTo(x, y);
    c.drawCircle(Offset(x, y), 2.6, pad);
    for (var seg = 0; seg < 3; seg++) {
      final len = (1 + rnd.nextInt(4)) * step;
      if (seg.isEven) {
        x += rnd.nextBool() ? len : -len;
      } else {
        y += rnd.nextBool() ? len : -len;
      }
      path.lineTo(x, y);
    }
    c.drawPath(path, trace);
    c.drawCircle(Offset(x, y), 6, glow);
    c.drawCircle(Offset(x, y), 2.6, pad);
  }
  final gear = Paint()
    ..style = PaintingStyle.stroke
    ..strokeWidth = 3
    ..color = p.accent.withValues(alpha: 0.10);
  _gear(c, Offset(s.width * 0.92, s.height * 0.12), math.min(s.width, s.height) * 0.12, gear);
  _gear(c, Offset(s.width * 0.06, s.height * 0.9), math.min(s.width, s.height) * 0.16, gear);
}

void _gear(Canvas c, Offset o, double r, Paint paint) {
  const teeth = 12;
  final path = Path();
  for (var i = 0; i <= teeth * 4; i++) {
    final a = i / (teeth * 4) * math.pi * 2;
    final rr = (i % 4 < 2) ? r : r * 0.84;
    final pt = o + Offset(math.cos(a) * rr, math.sin(a) * rr);
    i == 0 ? path.moveTo(pt.dx, pt.dy) : path.lineTo(pt.dx, pt.dy);
  }
  c.drawPath(path..close(), paint);
  c.drawCircle(o, r * 0.35, paint);
}

/// 塔罗牌：星夜，顶上一排月相，正中一圈淡金的星盘，四周描金边框。
void _tarot(Canvas c, Size s, math.Random rnd, SkinPalette p) {
  final dot = Paint();
  for (var i = 0; i < 160; i++) {
    dot.color = const Color(0xFFFFF4D6).withValues(alpha: 0.12 + rnd.nextDouble() * 0.5);
    c.drawCircle(Offset(rnd.nextDouble() * s.width, rnd.nextDouble() * s.height), 0.5 + rnd.nextDouble() * 1.1, dot);
  }
  final gold = Paint()..color = p.accent.withValues(alpha: 0.55);
  for (var i = 0; i < 14; i++) {
    _sparkle(c, Offset(rnd.nextDouble() * s.width, rnd.nextDouble() * s.height), 3 + rnd.nextDouble() * 5, gold);
  }
  // 星盘：两个同心圆，中间十二等分。
  final center = Offset(s.width / 2, s.height * 0.52);
  final R = math.min(s.width, s.height) * 0.42;
  final line = Paint()
    ..style = PaintingStyle.stroke
    ..strokeWidth = 1
    ..color = p.accent.withValues(alpha: 0.13);
  c.drawCircle(center, R, line);
  c.drawCircle(center, R * 0.86, line);
  c.drawCircle(center, R * 0.32, line);
  for (var i = 0; i < 12; i++) {
    final a = i / 12 * math.pi * 2;
    c.drawLine(
      center + Offset(math.cos(a), math.sin(a)) * R * 0.86,
      center + Offset(math.cos(a), math.sin(a)) * R,
      line,
    );
    _sparkle(c, center + Offset(math.cos(a + 0.26), math.sin(a + 0.26)) * R * 0.93, 3, gold);
  }
  // 顶上一排月相。
  final moonY = s.height * 0.07;
  final moon = Paint()..color = const Color(0xFFF2E3B3).withValues(alpha: 0.55);
  for (var i = 0; i < 7; i++) {
    final x = s.width / 2 + (i - 3) * 30.0;
    final o = Offset(x, moonY);
    final phase = (i - 3) / 3; // -1 .. 1
    final disc = Path()..addOval(Rect.fromCircle(center: o, radius: 7));
    final cut = Path()..addOval(Rect.fromCircle(center: o + Offset(phase * 9, 0), radius: 7));
    c.drawPath(i == 3 ? disc : Path.combine(PathOperation.difference, disc, cut), moon);
  }
  // 描金边框，四角一颗菱形。
  final frame = Paint()
    ..style = PaintingStyle.stroke
    ..strokeWidth = 1.4
    ..color = p.accent.withValues(alpha: 0.35);
  final r1 = Rect.fromLTWH(10, 10, s.width - 20, s.height - 20);
  c.drawRRect(RRect.fromRectAndRadius(r1, const Radius.circular(10)), frame);
  c.drawRRect(RRect.fromRectAndRadius(r1.deflate(5), const Radius.circular(7)), frame..strokeWidth = 0.7);
  for (final o in [r1.topLeft, r1.topRight, r1.bottomLeft, r1.bottomRight]) {
    final d = Path()
      ..moveTo(o.dx, o.dy - 7)
      ..lineTo(o.dx + 7, o.dy)
      ..lineTo(o.dx, o.dy + 7)
      ..lineTo(o.dx - 7, o.dy)
      ..close();
    c.drawPath(d, gold);
  }
}

/// 动漫人物：粉蓝渐变的天，大朵的云，飘着花瓣和闪光，左上角斜下来几道光。
void _anime(Canvas c, Size s, math.Random rnd, SkinPalette p) {
  final rays = Paint()..color = Colors.white.withValues(alpha: 0.10);
  for (var i = 0; i < 5; i++) {
    final a0 = 0.15 + i * 0.22;
    final path = Path()
      ..moveTo(0, 0)
      ..lineTo(math.cos(a0) * s.longestSide * 1.5, math.sin(a0) * s.longestSide * 1.5)
      ..lineTo(math.cos(a0 + 0.08) * s.longestSide * 1.5, math.sin(a0 + 0.08) * s.longestSide * 1.5)
      ..close();
    c.drawPath(path, rays);
  }
  final cloud = Paint()..color = Colors.white.withValues(alpha: 0.55);
  for (final (fx, fy, k) in [(0.15, 0.78, 1.0), (0.72, 0.86, 1.3), (0.88, 0.22, 0.7), (0.4, 0.95, 0.9)]) {
    final o = Offset(s.width * fx, s.height * fy);
    final r = math.min(s.width, s.height) * 0.07 * k;
    for (final (dx, dy, rr) in [
      (-1.4, 0.3, 0.8),
      (-0.5, -0.2, 1.1),
      (0.6, -0.1, 1.0),
      (1.5, 0.35, 0.75),
      (0.0, 0.45, 1.0),
    ]) {
      c.drawCircle(o + Offset(dx * r, dy * r), rr * r, cloud);
    }
  }
  final petal = Paint();
  for (var i = 0; i < 40; i++) {
    final o = Offset(rnd.nextDouble() * s.width, rnd.nextDouble() * s.height);
    petal.color = [
      const Color(0xFFFF8FB8),
      const Color(0xFFFFC2D8),
      Colors.white,
    ][rnd.nextInt(3)].withValues(alpha: 0.5 + rnd.nextDouble() * 0.35);
    c.save();
    c.translate(o.dx, o.dy);
    c.rotate(rnd.nextDouble() * math.pi);
    final w = 4 + rnd.nextDouble() * 4;
    final path = Path()
      ..moveTo(0, -w)
      ..quadraticBezierTo(w * 0.9, -w * 0.2, 0, w)
      ..quadraticBezierTo(-w * 0.9, -w * 0.2, 0, -w);
    c.drawPath(path, petal);
    c.restore();
  }
  final spark = Paint()..color = Colors.white.withValues(alpha: 0.85);
  for (var i = 0; i < 18; i++) {
    _sparkle(c, Offset(rnd.nextDouble() * s.width, rnd.nextDouble() * s.height), 2 + rnd.nextDouble() * 5, spark);
  }
}

/// 古希腊神话：爱琴海的天落到大理石，地平线上一座神庙的剪影，上下两条回纹。
void _myth(Canvas c, Size s, math.Random rnd, SkinPalette p) {
  // 太阳的光晕。
  final sunO = Offset(s.width * 0.8, s.height * 0.16);
  c.drawCircle(
    sunO,
    math.min(s.width, s.height) * 0.3,
    Paint()
      ..shader = RadialGradient(colors: [const Color(0x66FFE9B0), const Color(0x00FFE9B0)])
          .createShader(Rect.fromCircle(center: sunO, radius: math.min(s.width, s.height) * 0.3)),
  );
  // 神庙剪影：台基、柱子、三角山花。
  final temple = Paint()..color = const Color(0xFFFFFFFF).withValues(alpha: 0.22);
  final w = math.min(s.width * 0.7, 520.0);
  final base = s.height * 0.9;
  final left = (s.width - w) / 2;
  final colH = w * 0.32;
  c.drawRect(Rect.fromLTWH(left - 10, base, w + 20, 8), temple);
  c.drawRect(Rect.fromLTWH(left - 4, base - 6, w + 8, 6), temple);
  const cols = 8;
  for (var i = 0; i < cols; i++) {
    final x = left + 6 + i * (w - 12 - w * 0.05) / (cols - 1);
    c.drawRect(Rect.fromLTWH(x, base - 6 - colH, w * 0.05, colH), temple);
  }
  c.drawRect(Rect.fromLTWH(left - 4, base - 6 - colH - 10, w + 8, 10), temple);
  final pediment = Path()
    ..moveTo(left - 8, base - 6 - colH - 10)
    ..lineTo(left + w / 2, base - 6 - colH - 10 - w * 0.12)
    ..lineTo(left + w + 8, base - 6 - colH - 10)
    ..close();
  c.drawPath(pediment, temple);
  // 上下两条回纹。
  final key = Paint()
    ..style = PaintingStyle.stroke
    ..strokeWidth = 1.6
    ..color = p.accent.withValues(alpha: 0.45);
  _meander(c, 8, s.width, 12, key);
  _meander(c, s.height - 22, s.width, 12, key);
  // 几只飞鸟。
  final bird = Paint()
    ..style = PaintingStyle.stroke
    ..strokeWidth = 1.3
    ..color = Colors.white.withValues(alpha: 0.5);
  for (var i = 0; i < 6; i++) {
    final o = Offset(s.width * (0.1 + rnd.nextDouble() * 0.5), s.height * (0.12 + rnd.nextDouble() * 0.25));
    final k = 4 + rnd.nextDouble() * 4;
    c.drawPath(
      Path()
        ..moveTo(o.dx - k, o.dy)
        ..quadraticBezierTo(o.dx - k / 2, o.dy - k / 2, o.dx, o.dy)
        ..quadraticBezierTo(o.dx + k / 2, o.dy - k / 2, o.dx + k, o.dy),
      bird,
    );
  }
}

/// 一条回纹（希腊方形回字纹），高 [h]，从 y 开始横过整个宽度。
void _meander(Canvas c, double y, double width, double h, Paint paint) {
  final path = Path()..moveTo(0, y + h);
  for (var x = 0.0; x < width; x += h) {
    path
      ..lineTo(x, y)
      ..lineTo(x + h * 0.75, y)
      ..lineTo(x + h * 0.75, y + h * 0.6)
      ..lineTo(x + h * 0.35, y + h * 0.6)
      ..lineTo(x + h * 0.35, y + h * 0.3)
      ..moveTo(x + h * 0.75, y + h)
      ..lineTo(x + h, y + h);
  }
  c.drawPath(path, paint);
  c.drawLine(Offset(0, y - 3), Offset(width, y - 3), paint);
  c.drawLine(Offset(0, y + h + 3), Offset(width, y + h + 3), paint);
}

// ---------- 形象 ----------

/// 一个员工的形象。[variant] 是天体形态编号（0 太阳 .. 9 恒星），[selection] 0..1 选中程度，
/// [time] 共享时钟的秒数（让形象轻轻浮动），[seed] 让不同员工浮动错开。
class SkinFigurePainter extends CustomPainter {
  SkinFigurePainter({
    required this.skin,
    required this.variant,
    required this.radius,
    required this.seed,
    this.time,
    this.selection,
    this.hoverLift,
    this.haze,
    Listenable? repaint,
  }) : super(repaint: Listenable.merge([time, selection, hoverLift, repaint]));

  final AppSkin skin;
  final int variant;
  final double radius;
  final double seed;
  final ValueListenable<double>? time;
  final Animation<double>? selection;
  final ValueListenable<double>? hoverLift;
  final ValueGetter<double>? haze;

  @override
  void paint(Canvas canvas, Size size) {
    final t = time?.value ?? 0;
    final sel = selection?.value ?? 0;
    final lift = hoverLift?.value ?? 0;
    final far = (haze?.call() ?? 0).clamp(0.0, 1.0);
    final bob = math.sin(t * 1.6 + seed * math.pi * 2) * radius * 0.04;
    final center = size.center(Offset(0, bob));
    final r = radius * (1 + 0.08 * sel + 0.04 * lift);
    if (sel > 0 || lift > 0) {
      canvas.drawCircle(
        center,
        r * 1.25,
        Paint()
          ..color = skin.palette.accent.withValues(alpha: 0.28 * math.max(sel, lift))
          ..maskFilter = MaskFilter.blur(BlurStyle.normal, r * 0.25),
      );
    }
    if (far > 0) canvas.saveLayer(null, Paint()..color = Color.fromRGBO(255, 255, 255, 1 - far * 0.35));
    paintSkinFigure(canvas, center, r, skin, variant, tilt: math.sin(t * 0.9 + seed * 5) * 0.04);
    if (far > 0) canvas.restore();
  }

  @override
  bool shouldRepaint(SkinFigurePainter old) =>
      old.skin != skin || old.variant != variant || old.radius != radius || old.seed != seed;
}

/// 在 [center] 画半径 [r] 的形象。设置页的预览也用它。
void paintSkinFigure(Canvas c, Offset center, double r, AppSkin skin, int variant, {double tilt = 0}) {
  final v = variant % 10;
  final ink = skin.palette.inks[v % skin.palette.inks.length];
  c.save();
  c.translate(center.dx, center.dy);
  c.scale(r);
  c.rotate(tilt);
  switch (skin) {
    case AppSkin.cosmos:
      c.drawCircle(Offset.zero, 1, Paint()..color = ink);
    case AppSkin.notes:
      _noteFigure(c, v, ink, skin.palette.accent);
    case AppSkin.robots:
      _robotFigure(c, v, ink, skin.palette.accent);
    case AppSkin.tarot:
      _tarotFigure(c, v, ink, skin.palette.accent);
    case AppSkin.anime:
      _animeFigure(c, v, ink);
    case AppSkin.myth:
      _mythFigure(c, v, ink, skin.palette.accent);
  }
  c.restore();
}

Paint _fill(Color c) => Paint()..color = c;
Paint _stroke(Color c, double w) => Paint()
  ..color = c
  ..style = PaintingStyle.stroke
  ..strokeWidth = w
  ..strokeCap = StrokeCap.round
  ..strokeJoin = StrokeJoin.round;

Color _shade(Color c, double k) => Color.lerp(c, Colors.black, k)!;
Color _tint(Color c, double k) => Color.lerp(c, Colors.white, k)!;

/// 带渐变和描边的圆盘（音符、神话的底）。
void _disc(Canvas c, Color color, {double r = 1}) {
  final rect = Rect.fromCircle(center: Offset.zero, radius: r);
  c.drawCircle(
    Offset.zero,
    r,
    Paint()
      ..shader = RadialGradient(
        center: const Alignment(-0.35, -0.4),
        colors: [_tint(color, 0.35), color, _shade(color, 0.25)],
        stops: const [0, 0.6, 1],
      ).createShader(rect),
  );
}

// ----- 音符 -----

/// 音符符号，单位大小（符头半宽约 0.22，符干高约 0.9）。kind：0 四分、1 八分、2 二分、3 连着的两个八分。
void _noteGlyph(Canvas c, int kind, Color color, double stem) {
  final fill = _fill(color);
  final line = _stroke(color, stem);
  void head(Offset o, {bool hollow = false}) {
    c.save();
    c.translate(o.dx, o.dy);
    c.rotate(-0.35);
    final rect = Rect.fromCenter(center: Offset.zero, width: 0.46, height: 0.32);
    hollow ? c.drawOval(rect, _stroke(color, stem * 0.9)) : c.drawOval(rect, fill);
    c.restore();
  }

  switch (kind) {
    case 0:
      head(const Offset(-0.1, 0.45));
      c.drawLine(const Offset(0.11, 0.4), const Offset(0.11, -0.55), line);
    case 1:
      head(const Offset(-0.1, 0.45));
      c.drawLine(const Offset(0.11, 0.4), const Offset(0.11, -0.55), line);
      c.drawPath(
        Path()
          ..moveTo(0.11, -0.55)
          ..cubicTo(0.2, -0.3, 0.5, -0.2, 0.38, 0.12),
        line,
      );
    case 2:
      head(const Offset(-0.1, 0.45), hollow: true);
      c.drawLine(const Offset(0.11, 0.4), const Offset(0.11, -0.55), line);
    default:
      head(const Offset(-0.38, 0.5));
      head(const Offset(0.28, 0.38));
      c.drawLine(const Offset(-0.17, 0.45), const Offset(-0.17, -0.5), line);
      c.drawLine(const Offset(0.49, 0.33), const Offset(0.49, -0.62), line);
      c.drawPath(
        Path()
          ..moveTo(-0.17 - stem / 2, -0.5)
          ..lineTo(0.49 + stem / 2, -0.62)
          ..lineTo(0.49 + stem / 2, -0.47)
          ..lineTo(-0.17 - stem / 2, -0.35)
          ..close(),
        fill,
      );
  }
}

void _noteFigure(Canvas c, int v, Color ink, Color accent) {
  const dark = Color(0xFF1B1035);
  // 太阳（幕僚长）：外面一圈声波。
  if (v == 0) {
    for (var i = 1; i <= 3; i++) {
      c.drawArc(
        Rect.fromCircle(center: Offset.zero, radius: 1 + i * 0.13),
        -0.6,
        1.2,
        false,
        _stroke(accent.withValues(alpha: 0.7 - i * 0.18), 0.05),
      );
      c.drawArc(
        Rect.fromCircle(center: Offset.zero, radius: 1 + i * 0.13),
        math.pi - 0.6,
        1.2,
        false,
        _stroke(accent.withValues(alpha: 0.7 - i * 0.18), 0.05),
      );
    }
  }
  _disc(c, ink);
  c.drawCircle(Offset.zero, 0.86, _stroke(Colors.white.withValues(alpha: 0.35), 0.03));
  c.save();
  c.scale(0.95);
  switch (v) {
    case 0:
      _trebleClef(c, dark);
    case 1:
      _noteGlyph(c, 3, dark, 0.09);
    case 2:
      _noteGlyph(c, 0, dark, 0.09);
    case 3:
      _noteGlyph(c, 1, dark, 0.09);
    case 4:
      _noteGlyph(c, 2, dark, 0.09);
    case 5:
      // 全音符。
      c.save();
      c.rotate(-0.2);
      c.drawOval(Rect.fromCenter(center: Offset.zero, width: 0.8, height: 0.52), _stroke(dark, 0.16));
      c.restore();
    case 6:
      // 升号。
      final l = _stroke(dark, 0.08);
      c.drawLine(const Offset(-0.15, -0.6), const Offset(-0.15, 0.6), l);
      c.drawLine(const Offset(0.15, -0.66), const Offset(0.15, 0.54), l);
      final thick = _stroke(dark, 0.14);
      c.drawLine(const Offset(-0.4, -0.12), const Offset(0.4, -0.28), thick);
      c.drawLine(const Offset(-0.4, 0.28), const Offset(0.4, 0.12), thick);
    case 7:
      // 降号。
      c.drawLine(const Offset(-0.2, -0.7), const Offset(-0.2, 0.55), _stroke(dark, 0.09));
      c.drawPath(
        Path()
          ..moveTo(-0.2, 0.05)
          ..cubicTo(0.15, -0.2, 0.45, 0.05, -0.2, 0.55),
        _stroke(dark, 0.11),
      );
    case 8:
      // 低音谱号。
      c.drawPath(
        Path()
          ..moveTo(-0.45, -0.05)
          ..cubicTo(-0.5, -0.55, 0.3, -0.6, 0.3, -0.1)
          ..cubicTo(0.3, 0.3, -0.1, 0.5, -0.45, 0.62),
        _stroke(dark, 0.12),
      );
      c.drawCircle(const Offset(-0.38, -0.05), 0.12, _fill(dark));
      c.drawCircle(const Offset(0.5, -0.25), 0.07, _fill(dark));
      c.drawCircle(const Offset(0.5, 0.08), 0.07, _fill(dark));
    default:
      // 十六分音符（两道符尾）。
      _noteGlyph(c, 1, dark, 0.09);
      c.drawPath(
        Path()
          ..moveTo(0.11, -0.3)
          ..cubicTo(0.2, -0.08, 0.48, 0.02, 0.36, 0.32),
        _stroke(dark, 0.09),
      );
  }
  c.restore();
  // 高光。
  c.drawOval(
    Rect.fromCenter(center: const Offset(-0.38, -0.5), width: 0.5, height: 0.26),
    _fill(Colors.white.withValues(alpha: 0.22)),
  );
}

void _trebleClef(Canvas c, Color color) {
  final path = Path()
    ..moveTo(0.02, 0.32)
    ..cubicTo(-0.18, 0.3, -0.16, 0.05, 0.02, 0.05)
    ..cubicTo(0.25, 0.05, 0.3, 0.38, 0.05, 0.45)
    ..cubicTo(-0.3, 0.52, -0.45, 0.15, -0.25, -0.1)
    ..lineTo(0.12, -0.5)
    ..cubicTo(0.3, -0.72, 0.15, -0.95, 0.0, -0.78)
    ..cubicTo(-0.12, -0.6, -0.05, -0.2, 0.05, 0.25)
    ..lineTo(0.12, 0.62)
    ..cubicTo(0.16, 0.85, -0.1, 0.9, -0.15, 0.72);
  c.drawPath(path, _stroke(color, 0.09));
  c.drawCircle(const Offset(-0.12, 0.72), 0.09, _fill(color));
}

// ----- 小机器人 -----

void _robotFigure(Canvas c, int v, Color ink, Color accent) {
  final body = ink;
  final rim = _shade(ink, 0.35);
  final screen = const Color(0xFF0E1C24);
  final glow = v == 0 ? const Color(0xFFFFE066) : accent;
  final round = v.isOdd;
  // 天线。
  final antenna = (v * 3) % 5;
  final stick = _stroke(rim, 0.07);
  switch (antenna) {
    case 0:
      c.drawLine(const Offset(0, -0.62), const Offset(0, -0.92), stick);
      c.drawCircle(const Offset(0, -0.96), 0.11, _fill(glow));
    case 1:
      c.drawLine(const Offset(-0.3, -0.6), const Offset(-0.45, -0.92), stick);
      c.drawLine(const Offset(0.3, -0.6), const Offset(0.45, -0.92), stick);
      c.drawCircle(const Offset(-0.45, -0.94), 0.08, _fill(glow));
      c.drawCircle(const Offset(0.45, -0.94), 0.08, _fill(glow));
    case 2:
      c.drawLine(const Offset(0, -0.62), const Offset(0, -0.86), stick);
      c.drawOval(Rect.fromCenter(center: const Offset(0, -0.9), width: 0.7, height: 0.1), _fill(rim));
    case 3:
      c.drawArc(
        Rect.fromCenter(center: const Offset(0, -0.6), width: 0.6, height: 0.5),
        math.pi,
        math.pi,
        true,
        _fill(rim),
      );
      c.drawCircle(const Offset(0, -0.75), 0.07, _fill(glow));
    default:
      c.drawLine(const Offset(0, -0.62), const Offset(0, -0.8), stick);
      c.drawPath(
        Path()
          ..moveTo(-0.12, -0.8)
          ..lineTo(0.12, -0.8)
          ..lineTo(0, -1.02)
          ..close(),
        _fill(glow),
      );
  }
  // 幕僚长戴一顶小王冠。
  if (v == 0) {
    c.drawPath(
      Path()
        ..moveTo(-0.4, -0.62)
        ..lineTo(-0.42, -0.9)
        ..lineTo(-0.2, -0.74)
        ..lineTo(0, -0.98)
        ..lineTo(0.2, -0.74)
        ..lineTo(0.42, -0.9)
        ..lineTo(0.4, -0.62)
        ..close(),
      _fill(const Color(0xFFFFD34D)),
    );
  }
  // 耳朵（螺栓）。
  c.drawRRect(
    RRect.fromRectAndRadius(
      Rect.fromCenter(center: const Offset(-0.86, 0.02), width: 0.2, height: 0.4),
      const Radius.circular(0.06),
    ),
    _fill(rim),
  );
  c.drawRRect(
    RRect.fromRectAndRadius(
      Rect.fromCenter(center: const Offset(0.86, 0.02), width: 0.2, height: 0.4),
      const Radius.circular(0.06),
    ),
    _fill(rim),
  );
  // 头。
  final head = Rect.fromCenter(center: const Offset(0, 0.02), width: 1.56, height: 1.28);
  final headR = RRect.fromRectAndRadius(head, Radius.circular(round ? 0.6 : 0.24));
  c.drawRRect(
    headR,
    Paint()
      ..shader = LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: [_tint(body, 0.3), body, _shade(body, 0.15)],
      ).createShader(head),
  );
  c.drawRRect(headR, _stroke(rim, 0.05));
  // 脸屏。
  final face = Rect.fromCenter(center: const Offset(0, 0.04), width: 1.2, height: 0.84);
  c.drawRRect(RRect.fromRectAndRadius(face, Radius.circular(round ? 0.4 : 0.16)), _fill(screen));
  final eye = _fill(glow);
  final eyeGlow = Paint()
    ..color = glow.withValues(alpha: 0.5)
    ..maskFilter = const MaskFilter.blur(BlurStyle.normal, 0.08);
  switch (v % 5) {
    case 0:
      for (final x in [-0.28, 0.28]) {
        c.drawCircle(Offset(x, -0.06), 0.16, eyeGlow);
        c.drawCircle(Offset(x, -0.06), 0.12, eye);
        c.drawCircle(Offset(x + 0.04, -0.1), 0.04, _fill(Colors.white));
      }
    case 1:
      final bar = RRect.fromRectAndRadius(
        Rect.fromCenter(center: const Offset(0, -0.06), width: 0.88, height: 0.18),
        const Radius.circular(0.09),
      );
      c.drawRRect(bar, eyeGlow);
      c.drawRRect(bar, eye);
    case 2:
      for (final x in [-0.28, 0.28]) {
        c.drawRect(Rect.fromCenter(center: Offset(x, -0.06), width: 0.2, height: 0.2), eye);
      }
    case 3:
      // 开心的弯眼。
      for (final x in [-0.28, 0.28]) {
        c.drawArc(
          Rect.fromCenter(center: Offset(x, 0.0), width: 0.26, height: 0.24),
          math.pi,
          math.pi,
          false,
          _stroke(glow, 0.07),
        );
      }
    default:
      // 独眼。
      c.drawCircle(const Offset(0, -0.06), 0.24, eyeGlow);
      c.drawCircle(const Offset(0, -0.06), 0.19, eye);
      c.drawCircle(const Offset(0, -0.06), 0.08, _fill(screen));
  }
  // 嘴。
  switch ((v + 1) % 3) {
    case 0:
      for (var i = 0; i < 5; i++) {
        c.drawRect(Rect.fromLTWH(-0.25 + i * 0.105, 0.24, 0.07, 0.1), eye);
      }
    case 1:
      c.drawArc(
        Rect.fromCenter(center: const Offset(0, 0.2), width: 0.34, height: 0.22),
        0.2,
        math.pi - 0.4,
        false,
        _stroke(glow, 0.06),
      );
    default:
      c.drawLine(const Offset(-0.18, 0.29), const Offset(0.18, 0.29), _stroke(glow, 0.06));
  }
  // 腮红灯。
  c.drawCircle(const Offset(-0.48, 0.24), 0.06, _fill(const Color(0xFFFF8FA3).withValues(alpha: 0.8)));
  c.drawCircle(const Offset(0.48, 0.24), 0.06, _fill(const Color(0xFFFF8FA3).withValues(alpha: 0.8)));
  // 高光。
  c.drawRRect(
    RRect.fromRectAndRadius(Rect.fromLTWH(-0.62, -0.56, 0.4, 0.1), const Radius.circular(0.05)),
    _fill(Colors.white.withValues(alpha: 0.35)),
  );
}

// ----- 塔罗牌 -----

const _tarotNumerals = ['XIX', 'XVII', 'X', 'XVIII', 'XVI', 'IX', 'XXI', 'II', 'III', 'I'];

void _tarotFigure(Canvas c, int v, Color ink, Color accent) {
  const back = Color(0xFF1B1540);
  final gold = v == 0 ? const Color(0xFFFFD66B) : accent;
  final card = Rect.fromCenter(center: Offset.zero, width: 1.3, height: 2.0);
  // 牌的影子和牌面。
  c.drawRRect(
    RRect.fromRectAndRadius(card.shift(const Offset(0.05, 0.07)), const Radius.circular(0.12)),
    _fill(const Color(0x55000000)),
  );
  c.drawRRect(
    RRect.fromRectAndRadius(card, const Radius.circular(0.12)),
    Paint()
      ..shader = LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: [_tint(back, 0.12), back, _shade(back, 0.2)],
      ).createShader(card),
  );
  c.drawRRect(RRect.fromRectAndRadius(card, const Radius.circular(0.12)), _stroke(gold, 0.06));
  c.drawRRect(
    RRect.fromRectAndRadius(card.deflate(0.1), const Radius.circular(0.06)),
    _stroke(gold.withValues(alpha: 0.6), 0.02),
  );
  // 牌号（罗马数字），用线条画，不靠字体。
  _romanNumeral(c, _tarotNumerals[v], const Offset(0, -0.78), 0.16, _stroke(gold, 0.035));
  // 底下一道装饰线。
  c.drawLine(const Offset(-0.35, 0.78), const Offset(0.35, 0.78), _stroke(gold.withValues(alpha: 0.7), 0.025));
  c.drawCircle(const Offset(0, 0.78), 0.04, _fill(gold));
  // 牌心的图案。
  c.save();
  c.translate(0, 0.05);
  c.scale(0.5);
  final f = _fill(ink);
  final s = _stroke(ink, 0.1);
  switch (v) {
    case 0:
      // 太阳。
      for (var i = 0; i < 12; i++) {
        final a = i / 12 * math.pi * 2;
        c.drawLine(
          Offset(math.cos(a), math.sin(a)) * 0.62,
          Offset(math.cos(a), math.sin(a)) * (i.isEven ? 1.05 : 0.88),
          s,
        );
      }
      c.drawCircle(Offset.zero, 0.5, f);
      c.drawCircle(const Offset(-0.16, -0.06), 0.05, _fill(back));
      c.drawCircle(const Offset(0.16, -0.06), 0.05, _fill(back));
      c.drawArc(
        Rect.fromCenter(center: const Offset(0, 0.1), width: 0.36, height: 0.24),
        0.3,
        math.pi - 0.6,
        false,
        _stroke(back, 0.05),
      );
    case 1:
      // 星。
      _star(c, Offset.zero, 0.95, 0.38, 8, f);
      _star(c, const Offset(-0.75, -0.7), 0.22, 0.09, 4, f);
      _star(c, const Offset(0.75, 0.72), 0.18, 0.07, 4, f);
    case 2:
      // 命运之轮。
      c.drawCircle(Offset.zero, 0.9, s);
      c.drawCircle(Offset.zero, 0.55, s);
      c.drawCircle(Offset.zero, 0.15, f);
      for (var i = 0; i < 8; i++) {
        final a = i / 8 * math.pi * 2;
        c.drawLine(Offset(math.cos(a), math.sin(a)) * 0.15, Offset(math.cos(a), math.sin(a)) * 0.9, _stroke(ink, 0.06));
      }
    case 3:
      // 月亮。
      final disc = Path()..addOval(Rect.fromCircle(center: Offset.zero, radius: 0.8));
      final cut = Path()..addOval(Rect.fromCircle(center: const Offset(0.35, -0.2), radius: 0.7));
      c.drawPath(Path.combine(PathOperation.difference, disc, cut), f);
      _star(c, const Offset(0.55, 0.45), 0.2, 0.08, 4, f);
    case 4:
      // 高塔和闪电。
      c.drawRect(const Rect.fromLTWH(-0.3, -0.5, 0.6, 1.4), f);
      c.drawPath(
        Path()
          ..moveTo(-0.4, -0.5)
          ..lineTo(0.4, -0.5)
          ..lineTo(0, -0.9)
          ..close(),
        f,
      );
      c.drawRect(const Rect.fromLTWH(-0.08, 0.0, 0.16, 0.25), _fill(back));
      c.drawPath(
        Path()
          ..moveTo(0.95, -1.0)
          ..lineTo(0.45, -0.45)
          ..lineTo(0.7, -0.4)
          ..lineTo(0.3, 0.1),
        _stroke(gold, 0.09),
      );
    case 5:
      // 隐士的灯。
      c.drawLine(const Offset(0, -0.95), const Offset(0, -0.55), s);
      final lamp = Path()
        ..moveTo(-0.35, -0.5)
        ..lineTo(0.35, -0.5)
        ..lineTo(0.45, 0.4)
        ..lineTo(-0.45, 0.4)
        ..close();
      c.drawPath(lamp, s);
      c.drawCircle(const Offset(0, -0.05), 0.4, _fill(gold.withValues(alpha: 0.35)));
      _star(c, const Offset(0, -0.05), 0.28, 0.1, 6, _fill(gold));
      c.drawLine(const Offset(-0.5, 0.5), const Offset(0.5, 0.5), s);
    case 6:
      // 世界的花环。
      c.drawOval(Rect.fromCenter(center: Offset.zero, width: 1.2, height: 1.7), _stroke(ink, 0.14));
      for (var i = 0; i < 14; i++) {
        final a = i / 14 * math.pi * 2;
        final o = Offset(math.cos(a) * 0.6, math.sin(a) * 0.85);
        c.save();
        c.translate(o.dx, o.dy);
        c.rotate(a);
        c.drawOval(Rect.fromCenter(center: Offset.zero, width: 0.12, height: 0.26), _fill(_tint(ink, 0.3)));
        c.restore();
      }
      _star(c, Offset.zero, 0.3, 0.12, 5, _fill(gold));
    case 7:
      // 圣杯。
      c.drawPath(
        Path()
          ..moveTo(-0.6, -0.6)
          ..lineTo(0.6, -0.6)
          ..cubicTo(0.6, 0.1, 0.2, 0.2, 0.08, 0.25)
          ..lineTo(0.08, 0.6)
          ..lineTo(0.4, 0.8)
          ..lineTo(-0.4, 0.8)
          ..lineTo(-0.08, 0.6)
          ..lineTo(-0.08, 0.25)
          ..cubicTo(-0.2, 0.2, -0.6, 0.1, -0.6, -0.6)
          ..close(),
        f,
      );
      c.drawOval(Rect.fromCenter(center: const Offset(0, -0.6), width: 1.2, height: 0.2), _fill(_tint(ink, 0.35)));
    case 8:
      // 王冠。
      c.drawPath(
        Path()
          ..moveTo(-0.8, 0.4)
          ..lineTo(-0.85, -0.5)
          ..lineTo(-0.4, -0.05)
          ..lineTo(0, -0.75)
          ..lineTo(0.4, -0.05)
          ..lineTo(0.85, -0.5)
          ..lineTo(0.8, 0.4)
          ..close(),
        f,
      );
      for (final x in [-0.85, 0.0, 0.85]) {
        c.drawCircle(Offset(x, x == 0 ? -0.8 : -0.55), 0.1, _fill(gold));
      }
      c.drawRect(const Rect.fromLTWH(-0.8, 0.45, 1.6, 0.18), f);
    default:
      // 魔术师：无穷符号和一根短杖。
      final inf = Path()
        ..moveTo(0, -0.45)
        ..cubicTo(0.3, -0.85, 0.9, -0.75, 0.9, -0.45)
        ..cubicTo(0.9, -0.15, 0.3, -0.05, 0, -0.45)
        ..cubicTo(-0.3, -0.85, -0.9, -0.75, -0.9, -0.45)
        ..cubicTo(-0.9, -0.15, -0.3, -0.05, 0, -0.45);
      c.drawPath(inf, _stroke(gold, 0.1));
      c.drawLine(const Offset(-0.4, 0.9), const Offset(0.4, 0.1), _stroke(ink, 0.16));
      c.drawCircle(const Offset(0.4, 0.1), 0.12, _fill(_tint(ink, 0.5)));
  }
  c.restore();
}

/// 用线条画 I、V、X 组成的罗马数字，[center] 是正中，[h] 是字高。
void _romanNumeral(Canvas c, String text, Offset center, double h, Paint paint) {
  final w = h * 0.55;
  const gap = 0.05;
  double widthOf(String ch) => ch == 'I' ? 0 : w;
  final total = text.split('').fold<double>(0, (sum, ch) => sum + widthOf(ch)) + gap * (text.length - 1);
  var x = center.dx - total / 2;
  final top = center.dy - h / 2, bottom = center.dy + h / 2;
  for (final ch in text.split('')) {
    switch (ch) {
      case 'I':
        c.drawLine(Offset(x, top), Offset(x, bottom), paint);
      case 'V':
        c.drawLine(Offset(x, top), Offset(x + w / 2, bottom), paint);
        c.drawLine(Offset(x + w / 2, bottom), Offset(x + w, top), paint);
      default:
        c.drawLine(Offset(x, top), Offset(x + w, bottom), paint);
        c.drawLine(Offset(x + w, top), Offset(x, bottom), paint);
    }
    x += widthOf(ch) + gap;
  }
}

void _star(Canvas c, Offset o, double outer, double inner, int points, Paint paint) {
  final path = Path();
  for (var i = 0; i < points * 2; i++) {
    final a = -math.pi / 2 + i * math.pi / points;
    final r = i.isEven ? outer : inner;
    final p = o + Offset(math.cos(a), math.sin(a)) * r;
    i == 0 ? path.moveTo(p.dx, p.dy) : path.lineTo(p.dx, p.dy);
  }
  c.drawPath(path..close(), paint);
}

// ----- 动漫人物（原创 Q 版小人） -----

const _irises = [
  Color(0xFFB0306A), Color(0xFF3B6FD8), Color(0xFF2E9E6E), Color(0xFF8A4FD8), Color(0xFFD87A2E), //
  Color(0xFF3BA3B0), Color(0xFF6B4A2E), Color(0xFFD83B5E), Color(0xFF4A5BD8), Color(0xFF2E7A9E),
];

void _animeFigure(Canvas c, int v, Color hair) {
  const skin = Color(0xFFFFE6D6);
  final hairDark = _shade(hair, 0.25);
  final hairFill = Paint()
    ..shader = LinearGradient(
      begin: Alignment.topCenter,
      end: Alignment.bottomCenter,
      colors: [_tint(hair, 0.2), hair, hairDark],
    ).createShader(const Rect.fromLTWH(-1, -1, 2, 2));
  // 身后的头发：长发、双马尾、马尾、丸子头。
  switch (v) {
    case 0 || 4:
      c.drawRRect(
        RRect.fromRectAndRadius(const Rect.fromLTWH(-0.8, -0.4, 1.6, 1.25), const Radius.circular(0.35)),
        hairFill,
      );
    case 2:
      c.drawOval(Rect.fromCenter(center: const Offset(-0.85, 0.35), width: 0.42, height: 0.85), hairFill);
      c.drawOval(Rect.fromCenter(center: const Offset(0.85, 0.35), width: 0.42, height: 0.85), hairFill);
    case 6:
      c.drawOval(Rect.fromCenter(center: const Offset(0.78, -0.1), width: 0.5, height: 0.9), hairFill);
    case 8:
      c.drawCircle(const Offset(-0.55, -0.75), 0.28, hairFill);
      c.drawCircle(const Offset(0.55, -0.75), 0.28, hairFill);
    default:
      break;
  }
  // 头发的后半圈。
  c.drawCircle(const Offset(0, -0.08), 0.8, hairFill);
  // 猫耳（帽兜上的耳朵）。
  if (v == 5) {
    for (final sx in [-1.0, 1.0]) {
      c.drawPath(
        Path()
          ..moveTo(sx * 0.35, -0.75)
          ..lineTo(sx * 0.72, -1.08)
          ..lineTo(sx * 0.74, -0.45)
          ..close(),
        hairFill,
      );
      c.drawPath(
        Path()
          ..moveTo(sx * 0.46, -0.7)
          ..lineTo(sx * 0.67, -0.92)
          ..lineTo(sx * 0.68, -0.58)
          ..close(),
        _fill(const Color(0xFFFFB3C8)),
      );
    }
  }
  // 脸。
  c.drawOval(Rect.fromCenter(center: const Offset(0, 0.14), width: 1.22, height: 1.12), _fill(skin));
  // 刘海：一排尖。
  final bangs = Path()..moveTo(-0.72, 0.05);
  const tips = 6;
  for (var i = 0; i < tips; i++) {
    final x0 = -0.72 + i * 1.44 / tips;
    final x1 = x0 + 1.44 / tips;
    final dip = (v == 3 || v == 7) ? 0.06 : (i.isEven ? -0.1 : -0.02);
    bangs.quadraticBezierTo((x0 + x1) / 2, -0.38 + dip, x1, (i == tips - 1) ? 0.05 : -0.08 + (i.isEven ? 0.12 : 0.18));
  }
  bangs
    ..cubicTo(0.75, -0.6, 0.4, -0.88, 0, -0.88)
    ..cubicTo(-0.4, -0.88, -0.75, -0.6, -0.72, 0.05)
    ..close();
  c.drawPath(bangs, hairFill);
  // 刺猬头：头顶几根尖。
  if (v == 3) {
    for (final (x, a) in [(-0.45, -0.6), (-0.1, -0.2), (0.3, 0.3)]) {
      c.save();
      c.translate(x, -0.78);
      c.rotate(a);
      c.drawPath(
        Path()
          ..moveTo(-0.18, 0.05)
          ..lineTo(0, -0.38)
          ..lineTo(0.18, 0.05)
          ..close(),
        hairFill,
      );
      c.restore();
    }
  }
  // 呆毛。
  if (v == 1 || v == 9) {
    c.drawPath(
      Path()
        ..moveTo(0.02, -0.85)
        ..cubicTo(0.0, -1.15, 0.3, -1.15, 0.22, -0.98),
      _stroke(hair, 0.07),
    );
  }
  // 发光（头发上的高光带）。
  c.drawArc(
    Rect.fromCenter(center: const Offset(0, -0.1), width: 1.2, height: 1.1),
    -2.5,
    0.9,
    false,
    _stroke(Colors.white.withValues(alpha: 0.35), 0.06),
  );
  // 眼睛：大眼，虹膜上深下浅，两个高光。
  final iris = _irises[v];
  for (final sx in [-1.0, 1.0]) {
    final o = Offset(sx * 0.27, 0.2);
    final eye = Rect.fromCenter(center: o, width: 0.24, height: 0.32);
    c.drawOval(eye.inflate(0.02), _fill(Colors.white));
    c.drawOval(
      eye,
      Paint()
        ..shader = LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: [_shade(iris, 0.45), iris, _tint(iris, 0.45)],
        ).createShader(eye),
    );
    c.drawOval(Rect.fromCenter(center: o + const Offset(0, 0.02), width: 0.1, height: 0.14), _fill(_shade(iris, 0.6)));
    c.drawCircle(o + Offset(-0.04 * sx + 0.03, -0.07), 0.05, _fill(Colors.white));
    c.drawCircle(o + const Offset(-0.04, 0.08), 0.022, _fill(Colors.white.withValues(alpha: 0.9)));
    // 上眼线。
    c.drawArc(eye.inflate(0.03), math.pi * 1.1, math.pi * 0.8, false, _stroke(const Color(0xFF2B1B24), 0.045));
  }
  // 腮红、嘴。
  c.drawOval(
    Rect.fromCenter(center: const Offset(-0.42, 0.42), width: 0.2, height: 0.09),
    _fill(const Color(0x66FF6F91)),
  );
  c.drawOval(
    Rect.fromCenter(center: const Offset(0.42, 0.42), width: 0.2, height: 0.09),
    _fill(const Color(0x66FF6F91)),
  );
  if (v.isEven) {
    c.drawArc(
      Rect.fromCenter(center: const Offset(0, 0.44), width: 0.16, height: 0.12),
      0.2,
      math.pi - 0.4,
      false,
      _stroke(const Color(0xFF8A3B4A), 0.035),
    );
  } else {
    c.drawPath(
      Path()
        ..moveTo(-0.07, 0.45)
        ..quadraticBezierTo(0, 0.56, 0.07, 0.45)
        ..close(),
      _fill(const Color(0xFFC0485E)),
    );
  }
  // 配饰。
  switch (v) {
    case 0:
      // 幕僚长：一顶小王冠和星星发卡。
      c.drawPath(
        Path()
          ..moveTo(-0.3, -0.78)
          ..lineTo(-0.34, -1.08)
          ..lineTo(-0.15, -0.92)
          ..lineTo(0, -1.15)
          ..lineTo(0.15, -0.92)
          ..lineTo(0.34, -1.08)
          ..lineTo(0.3, -0.78)
          ..close(),
        _fill(const Color(0xFFFFD34D)),
      );
      _star(c, const Offset(0.58, -0.35), 0.16, 0.07, 5, _fill(const Color(0xFFFFF1A8)));
    case 1:
      // 圆眼镜。
      for (final sx in [-1.0, 1.0]) {
        c.drawCircle(Offset(sx * 0.27, 0.2), 0.2, _stroke(const Color(0xFF3A2E3A), 0.04));
      }
      c.drawLine(const Offset(-0.07, 0.18), const Offset(0.07, 0.18), _stroke(const Color(0xFF3A2E3A), 0.04));
    case 2:
      // 双马尾的发圈。
      c.drawCircle(const Offset(-0.78, -0.02), 0.08, _fill(const Color(0xFFFF4F8B)));
      c.drawCircle(const Offset(0.78, -0.02), 0.08, _fill(const Color(0xFFFF4F8B)));
    case 4:
      // 蝴蝶结。
      final bow = _fill(const Color(0xFFFF4F8B));
      c.drawPath(
        Path()
          ..moveTo(0.4, -0.7)
          ..lineTo(0.15, -0.85)
          ..lineTo(0.15, -0.55)
          ..close(),
        bow,
      );
      c.drawPath(
        Path()
          ..moveTo(0.4, -0.7)
          ..lineTo(0.65, -0.85)
          ..lineTo(0.65, -0.55)
          ..close(),
        bow,
      );
      c.drawCircle(const Offset(0.4, -0.7), 0.06, bow);
    case 6:
      // 发带。
      c.drawArc(
        Rect.fromCenter(center: const Offset(0, -0.05), width: 1.5, height: 1.4),
        math.pi * 1.15,
        math.pi * 0.7,
        false,
        _stroke(const Color(0xFFE63946), 0.09),
      );
    case 7:
      // 贝雷帽。
      c.drawOval(
        Rect.fromCenter(center: const Offset(-0.1, -0.78), width: 1.4, height: 0.42),
        _fill(const Color(0xFF3D3B6B)),
      );
      c.drawCircle(const Offset(-0.1, -1.0), 0.05, _fill(const Color(0xFF3D3B6B)));
    case 8:
      // 耳机。
      c.drawArc(
        Rect.fromCenter(center: const Offset(0, -0.05), width: 1.75, height: 1.6),
        math.pi * 1.05,
        math.pi * 0.9,
        false,
        _stroke(const Color(0xFF2B2D42), 0.08),
      );
      for (final sx in [-1.0, 1.0]) {
        c.drawRRect(
          RRect.fromRectAndRadius(
            Rect.fromCenter(center: Offset(sx * 0.8, 0.1), width: 0.24, height: 0.4),
            const Radius.circular(0.1),
          ),
          _fill(const Color(0xFF2B2D42)),
        );
        c.drawCircle(Offset(sx * 0.8, 0.1), 0.06, _fill(const Color(0xFF4FE3D6)));
      }
    case 9:
      // 花发卡。
      for (var i = 0; i < 5; i++) {
        final a = i / 5 * math.pi * 2;
        c.drawCircle(
          const Offset(-0.55, -0.45) + Offset(math.cos(a), math.sin(a)) * 0.09,
          0.07,
          _fill(const Color(0xFFFFFFFF)),
        );
      }
      c.drawCircle(const Offset(-0.55, -0.45), 0.05, _fill(const Color(0xFFFFC857)));
    default:
      break;
  }
}

// ----- 古希腊神话人物（大理石半身像，原创图形） -----

void _mythFigure(Canvas c, int v, Color ink, Color accent) {
  const marble = Color(0xFFF2EADB);
  const marbleShade = Color(0xFFD9CDB6);
  const line = Color(0xFF6E6252);
  final gold = v == 0 ? const Color(0xFFFFCF5A) : accent;
  // 圆章：底色 + 金边 + 一圈点。
  _disc(c, ink);
  c.drawCircle(Offset.zero, 0.97, _stroke(gold, 0.06));
  for (var i = 0; i < 24; i++) {
    final a = i / 24 * math.pi * 2;
    c.drawCircle(Offset(math.cos(a), math.sin(a)) * 0.88, 0.025, _fill(gold.withValues(alpha: 0.8)));
  }
  c.save();
  c.clipPath(Path()..addOval(Rect.fromCircle(center: Offset.zero, radius: 0.84)));
  // 背后的东西（在人后面）。
  switch (v) {
    case 0:
      // 宙斯式的雷电。
      c.drawPath(
        Path()
          ..moveTo(0.75, -0.75)
          ..lineTo(0.45, -0.2)
          ..lineTo(0.62, -0.18)
          ..lineTo(0.38, 0.35)
          ..lineTo(0.5, 0.33)
          ..lineTo(0.3, 0.7),
        _stroke(gold, 0.08),
      );
    case 2:
      // 三叉戟。
      final tri = _stroke(gold, 0.06);
      c.drawLine(const Offset(0.62, 0.9), const Offset(0.62, -0.55), tri);
      c.drawPath(
        Path()
          ..moveTo(0.42, -0.6)
          ..lineTo(0.42, -0.4)
          ..quadraticBezierTo(0.42, -0.3, 0.62, -0.3)
          ..quadraticBezierTo(0.82, -0.3, 0.82, -0.4)
          ..lineTo(0.82, -0.6),
        tri,
      );
    case 3:
      // 光环（日神式）。
      for (var i = 0; i < 16; i++) {
        final a = i / 16 * math.pi * 2;
        c.drawLine(
          const Offset(0, -0.25) + Offset(math.cos(a), math.sin(a)) * 0.55,
          const Offset(0, -0.25) + Offset(math.cos(a), math.sin(a)) * 0.8,
          _stroke(gold.withValues(alpha: 0.8), 0.04),
        );
      }
    case 5:
      // 弓。
      c.drawArc(
        Rect.fromCenter(center: const Offset(0.55, 0.05), width: 0.5, height: 1.3),
        -math.pi / 2,
        math.pi,
        false,
        _stroke(gold, 0.05),
      );
      c.drawLine(
        const Offset(0.55, -0.6),
        const Offset(0.55, 0.7),
        _stroke(Colors.white.withValues(alpha: 0.7), 0.015),
      );
    case 7:
      // 扇贝。
      final shell = Path()..moveTo(0, 0.2);
      for (var i = 0; i <= 8; i++) {
        final a = math.pi + i / 8 * math.pi;
        shell.lineTo(math.cos(a) * 0.78, -0.2 + math.sin(a) * 0.62);
      }
      c.drawPath(shell..close(), _fill(const Color(0xFFF7D6C8).withValues(alpha: 0.85)));
      for (var i = 1; i < 8; i++) {
        final a = math.pi + i / 8 * math.pi;
        c.drawLine(
          const Offset(0, 0.2),
          Offset(math.cos(a) * 0.78, -0.2 + math.sin(a) * 0.62),
          _stroke(const Color(0xFFE0A896), 0.02),
        );
      }
    case 9:
      // 锤子。
      c.drawLine(const Offset(0.7, 0.75), const Offset(0.45, -0.1), _stroke(const Color(0xFF8C6A4A), 0.07));
      c.save();
      c.translate(0.42, -0.2);
      c.rotate(-0.3);
      c.drawRect(Rect.fromCenter(center: Offset.zero, width: 0.42, height: 0.2), _fill(const Color(0xFF9AA3AD)));
      c.restore();
    default:
      break;
  }
  // 肩和披风（希腊式长袍斜搭在肩上）。
  final robe = Path()
    ..moveTo(-0.9, 0.95)
    ..quadraticBezierTo(-0.75, 0.42, -0.2, 0.4)
    ..lineTo(0.2, 0.4)
    ..quadraticBezierTo(0.75, 0.42, 0.9, 0.95)
    ..close();
  c.drawPath(robe, _fill(marble));
  c.drawPath(
    Path()
      ..moveTo(-0.55, 0.45)
      ..quadraticBezierTo(0.1, 0.65, 0.55, 0.95)
      ..lineTo(0.3, 0.95)
      ..quadraticBezierTo(-0.1, 0.7, -0.6, 0.55)
      ..close(),
    _fill(marbleShade),
  );
  for (var i = 0; i < 3; i++) {
    c.drawLine(
      Offset(-0.3 + i * 0.25, 0.62 + i * 0.05),
      Offset(-0.15 + i * 0.25, 0.92),
      _stroke(line.withValues(alpha: 0.35), 0.02),
    );
  }
  // 脖子和脸。
  c.drawRect(const Rect.fromLTWH(-0.12, 0.1, 0.24, 0.34), _fill(marbleShade));
  c.drawOval(Rect.fromCenter(center: const Offset(0, -0.14), width: 0.66, height: 0.8), _fill(marble));
  // 头发（一圈小卷）。
  final curl = _fill(const Color(0xFFE4D9C4));
  final helmet = v == 1 || v == 4;
  if (!helmet && v != 6 && v != 9) {
    for (var i = 0; i < 9; i++) {
      final a = math.pi + i / 8 * math.pi;
      c.drawCircle(const Offset(0, -0.18) + Offset(math.cos(a) * 0.36, math.sin(a) * 0.42), 0.11, curl);
    }
  }
  // 丸子发髻。
  if (v == 7) c.drawCircle(const Offset(0, -0.66), 0.14, curl);
  // 胡子（宙斯、海神、匠神）。
  if (v == 0 || v == 2 || v == 9) {
    final beard = Path()
      ..moveTo(-0.32, -0.08)
      ..quadraticBezierTo(-0.36, 0.35, 0, 0.42)
      ..quadraticBezierTo(0.36, 0.35, 0.32, -0.08)
      ..quadraticBezierTo(0, 0.12, -0.32, -0.08)
      ..close();
    c.drawPath(beard, curl);
    for (var i = 0; i < 4; i++) {
      c.drawCircle(
        Offset(-0.18 + i * 0.12, 0.25 + (i == 1 || i == 2 ? 0.08 : 0)),
        0.07,
        _fill(const Color(0xFFDCCFB6)),
      );
    }
  }
  // 五官：雕像式的杏仁眼、鼻梁。
  for (final sx in [-1.0, 1.0]) {
    c.drawArc(
      Rect.fromCenter(center: Offset(sx * 0.13, -0.16), width: 0.14, height: 0.07),
      0,
      math.pi,
      false,
      _stroke(line, 0.025),
    );
    c.drawLine(Offset(sx * 0.2, -0.26), Offset(sx * 0.07, -0.25), _stroke(line.withValues(alpha: 0.7), 0.02));
  }
  c.drawPath(
    Path()
      ..moveTo(-0.01, -0.22)
      ..lineTo(-0.04, -0.04)
      ..lineTo(0.03, -0.03),
    _stroke(line.withValues(alpha: 0.6), 0.02),
  );
  if (!(v == 0 || v == 2 || v == 9)) {
    c.drawLine(const Offset(-0.06, 0.06), const Offset(0.06, 0.06), _stroke(line.withValues(alpha: 0.7), 0.02));
  }
  // 头上的东西。
  // 月桂冠：左右各一串叶子，沿着头顶往上长。
  void wreath(Color color) {
    for (final sx in [-1.0, 1.0]) {
      for (var i = 0; i < 6; i++) {
        final a = math.pi * (1.02 + i * 0.075);
        final o = Offset((math.cos(a) * 0.4).abs(), math.sin(a) * 0.46 - 0.16);
        c.save();
        c.translate(sx * o.dx.abs(), o.dy);
        c.rotate(sx * (a - math.pi * 1.5));
        c.drawOval(Rect.fromCenter(center: Offset.zero, width: 0.1, height: 0.22), _fill(color));
        c.restore();
      }
    }
  }

  switch (v) {
    case 0 || 3:
      wreath(v == 0 ? gold : const Color(0xFF7FAE5A));
    case 1:
      // 高冠头盔（往上推着，露出脸）。
      c.drawArc(
        Rect.fromCenter(center: const Offset(0, -0.3), width: 0.78, height: 0.7),
        math.pi,
        math.pi,
        true,
        _fill(const Color(0xFFB8A27A)),
      );
      c.drawRect(const Rect.fromLTWH(-0.39, -0.32, 0.78, 0.08), _fill(const Color(0xFF9C8660)));
      c.drawPath(
        Path()
          ..moveTo(-0.05, -0.62)
          ..cubicTo(-0.1, -0.95, 0.45, -0.95, 0.5, -0.6)
          ..lineTo(0.05, -0.6)
          ..close(),
        _fill(const Color(0xFF2A6F97)),
      );
    case 4:
      // 全盔，只露出眼睛的缝和下巴，红色盔缨。
      c.drawPath(
        Path()
          ..moveTo(-0.38, 0.15)
          ..lineTo(-0.4, -0.3)
          ..quadraticBezierTo(-0.4, -0.66, 0, -0.68)
          ..quadraticBezierTo(0.4, -0.66, 0.4, -0.3)
          ..lineTo(0.38, 0.15)
          ..lineTo(0.12, 0.15)
          ..lineTo(0.08, -0.08)
          ..lineTo(-0.08, -0.08)
          ..lineTo(-0.12, 0.15)
          ..close(),
        _fill(const Color(0xFFB08D57)),
      );
      c.drawLine(const Offset(-0.28, -0.18), const Offset(-0.06, -0.16), _stroke(const Color(0xFF2B2118), 0.05));
      c.drawLine(const Offset(0.28, -0.18), const Offset(0.06, -0.16), _stroke(const Color(0xFF2B2118), 0.05));
      c.drawPath(
        Path()
          ..moveTo(-0.45, -0.62)
          ..quadraticBezierTo(0, -1.05, 0.45, -0.62)
          ..lineTo(0.3, -0.62)
          ..quadraticBezierTo(0, -0.85, -0.3, -0.62)
          ..close(),
        _fill(const Color(0xFFC0392B)),
      );
    case 5:
      // 额上的新月。
      final disc = Path()..addOval(Rect.fromCircle(center: const Offset(0, -0.55), radius: 0.12));
      final cut = Path()..addOval(Rect.fromCircle(center: const Offset(0, -0.6), radius: 0.11));
      c.drawPath(Path.combine(PathOperation.difference, disc, cut), _fill(const Color(0xFFF4F1FF)));
    case 6:
      // 带翅膀的宽檐帽。
      c.drawOval(
        Rect.fromCenter(center: const Offset(0, -0.45), width: 0.95, height: 0.2),
        _fill(const Color(0xFF8C7A5B)),
      );
      c.drawArc(
        Rect.fromCenter(center: const Offset(0, -0.45), width: 0.6, height: 0.5),
        math.pi,
        math.pi,
        true,
        _fill(const Color(0xFF9C8A6B)),
      );
      for (final sx in [-1.0, 1.0]) {
        for (var i = 0; i < 3; i++) {
          c.save();
          c.translate(sx * 0.32, -0.58);
          c.rotate(sx * (-0.4 - i * 0.35));
          c.drawOval(Rect.fromLTWH(sx < 0 ? -0.32 : 0, -0.05, 0.32, 0.1), _fill(Colors.white));
          c.restore();
        }
      }
    case 7:
      // 珍珠项链。
      for (var i = 0; i < 7; i++) {
        final a = 0.35 + i / 6 * (math.pi - 0.7);
        c.drawCircle(const Offset(0, 0.2) + Offset(math.cos(a) * 0.2, math.sin(a) * 0.16), 0.03, _fill(Colors.white));
      }
    case 8:
      // 葡萄藤冠。
      wreath(const Color(0xFF5B8E3E));
      for (final o in [const Offset(-0.32, -0.42), const Offset(0.32, -0.42)]) {
        for (var i = 0; i < 6; i++) {
          c.drawCircle(o + Offset((i % 3 - 1) * 0.07, (i ~/ 3) * 0.07), 0.045, _fill(const Color(0xFF6A3D8F)));
        }
      }
    case 9:
      // 工匠的尖帽。
      c.drawPath(
        Path()
          ..moveTo(-0.34, -0.36)
          ..quadraticBezierTo(-0.3, -0.8, 0.05, -0.82)
          ..quadraticBezierTo(0.3, -0.75, 0.34, -0.36)
          ..close(),
        _fill(const Color(0xFF7A5C3E)),
      );
    default:
      break;
  }
  c.restore();
}
