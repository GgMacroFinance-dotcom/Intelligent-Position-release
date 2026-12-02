// 设置“外观”里选主题皮肤：每套一张小预览（背景 + 三个形象），点一下就换。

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
              for (final skin in AppSkin.values)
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
        // 天穹没有形象，画几颗示意的星球。
        const colors = {0: Color(0xFFE6AD48), 3: Color(0xFF3E84D6), 7: Color(0xFFD6633E)};
        canvas.drawCircle(o, r * k * 0.8, Paint()..color = colors[variant]!);
      } else {
        paintSkinFigure(canvas, o, r * k, skin, variant);
      }
    }
  }

  @override
  bool shouldRepaint(SkinPreviewPainter old) => old.skin != skin;
}
