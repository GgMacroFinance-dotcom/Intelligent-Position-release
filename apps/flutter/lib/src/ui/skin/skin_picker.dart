// 设置“外观”里选主题皮肤：每套一张小预览（背景 + 三个形象），点一下就换。

import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../shell/tokens.dart';
import 'skin.dart';
import 'skin_art.dart';

class SkinPicker extends StatelessWidget {
  const SkinPicker({super.key});

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<AppSkin>(
      valueListenable: appSkin,
      builder: (context, current, _) => LayoutBuilder(
        builder: (context, box) {
          // 宽的一行三张，窄的（手机）一行两张。
          final cols = box.maxWidth >= 480 ? 3 : 2;
          const gap = 10.0;
          final w = (box.maxWidth - gap * (cols - 1)) / cols;
          return Wrap(
            spacing: gap,
            runSpacing: gap,
            children: [
              for (final skin in availableSkins)
                SizedBox(
                  width: w,
                  child: _SkinCard(skin: skin, selected: skin == current),
                ),
            ],
          );
        },
      ),
    );
  }
}

class _SkinCard extends StatelessWidget {
  const _SkinCard({required this.skin, required this.selected});

  final AppSkin skin;
  final bool selected;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    return Semantics(
      button: true,
      selected: selected,
      label: skin.label,
      child: InkWell(
        key: ValueKey('skin-${skin.code}'),
        onTap: () => setSkin(skin),
        borderRadius: BorderRadius.circular(Radii.x3),
        child: AnimatedContainer(
          duration: Motion.fast,
          padding: const EdgeInsets.all(6),
          decoration: BoxDecoration(
            color: selected ? s.raised : s.card,
            borderRadius: BorderRadius.circular(Radii.x3),
            border: Border.all(color: selected ? s.accent : Colors.transparent, width: 2),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              ClipRRect(
                borderRadius: BorderRadius.circular(Radii.xl),
                child: AspectRatio(
                  aspectRatio: 16 / 10,
                  child: CustomPaint(painter: SkinPreviewPainter(skin)),
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(4, 8, 4, 2),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        skin.label,
                        style: TextStyle(color: s.ink, fontSize: 13.5, fontWeight: FontWeight.w600),
                      ),
                    ),
                    if (selected) Icon(Icons.check_circle, size: 16, color: s.accent),
                  ],
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(4, 0, 4, 4),
                child: Text(
                  skin.blurb,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: s.inkSecondary, fontSize: 11.5, height: 1.3),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// 预览：皮肤的背景，中间一个幕僚长，两边各一个员工。
class SkinPreviewPainter extends CustomPainter {
  const SkinPreviewPainter(this.skin);

  final AppSkin skin;

  @override
  void paint(Canvas canvas, Size size) {
    SkinBackdropPainter(skin).paint(canvas, size);
    final r = size.height * 0.2;
    final y = size.height * 0.55;
    final spots = [(0.2, 3, 0.8), (0.8, 7, 0.8), (0.5, 0, 1.0)];
    for (final (fx, variant, k) in spots) {
      final o = Offset(size.width * fx, y - (variant == 0 ? r * 0.15 : 0));
      if (skin == AppSkin.cosmos) {
        _paintAsciiPreviewOrb(canvas, o, r * k * 0.85, variant);
      } else {
        paintSkinFigure(canvas, o, r * k, skin, variant);
      }
    }
  }

  void _paintAsciiPreviewOrb(Canvas canvas, Offset center, double radius, int variant) {
    final (base, hi, isSun, ringed) = switch (variant) {
      0 => (const Color(0xFFD68624), const Color(0xFFFFF6D6), true, false),
      3 => (const Color(0xFF2860B8), const Color(0xFF9EE4FF), false, false),
      _ => (const Color(0xFFC47A3B), const Color(0xFFFFE5B8), false, true),
    };
    canvas.drawCircle(
      center,
      radius * 1.25,
      Paint()
        ..color = hi.withValues(alpha: 0.22)
        ..maskFilter = const MaskFilter.blur(BlurStyle.normal, 6),
    );
    if (isSun) {
      for (var i = 0; i < 12; i++) {
        final a = i * math.pi / 6;
        for (final f in [1.18, 1.38]) {
          canvas.drawCircle(
            center + Offset(math.cos(a), math.sin(a)) * (radius * f),
            1.0,
            Paint()..color = hi.withValues(alpha: f < 1.3 ? 0.85 : 0.45),
          );
        }
      }
    }
    canvas.drawCircle(center, radius, Paint()..color = base);
    const chars = ['#', '@', '%', '*', '+', ':', '·'];
    const stepX = 3.6, stepY = 4.4;
    for (var dy = -radius + 2; dy <= radius - 2; dy += stepY) {
      for (var dx = -radius + 2; dx <= radius - 2; dx += stepX) {
        final rr = (dx * dx + dy * dy) / (radius * radius);
        if (rr > 0.92) continue;
        final shade = ((-dx - dy) / (radius * 1.4) * 0.5 + 0.55).clamp(0.0, 1.0);
        final ch = chars[((1.0 - shade) * (chars.length - 1)).round()];
        final tp = TextPainter(
          text: TextSpan(
            text: ch,
            style: TextStyle(
              fontFamily: 'Menlo',
              fontFamilyFallback: const ['monospace'],
              fontSize: 4.4,
              height: 1,
              color: Color.lerp(base, hi, 0.45 + 0.55 * shade),
            ),
          ),
          textDirection: TextDirection.ltr,
        )..layout();
        tp.paint(canvas, center + Offset(dx - tp.width / 2, dy - tp.height / 2));
        tp.dispose();
      }
    }
    if (ringed) {
      canvas.save();
      canvas.translate(center.dx, center.dy);
      canvas.rotate(-0.35);
      canvas.drawOval(
        Rect.fromCenter(center: Offset.zero, width: radius * 3.0, height: radius * 0.82),
        Paint()
          ..color = hi.withValues(alpha: 0.78)
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.3,
      );
      canvas.restore();
    }
  }

  @override
  bool shouldRepaint(SkinPreviewPainter old) => old.skin != skin;
}
