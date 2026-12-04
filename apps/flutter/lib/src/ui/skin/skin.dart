// 主题皮肤（试做，2026-12-02 维护者要的 5 套：音符、小机器人、塔罗牌、动漫人物、古希腊神话人物）。
//
// 一套皮肤换三样东西：
//   - 配色：浅色、深色、浮空玻璃窗各一套 [Shell]（tokens.dart 的 shellTheme / glassTheme 按皮肤取）；
//   - 背景：不用天穹的着色器，换成 skin_art.dart 里程序画的图案（不用任何图片，开源也不涉及第三方美术）；
//   - 天体：太阳（幕僚长）和各员工的星球换成皮肤里的形象（音符、机器人头、塔罗牌、动漫小人、神话人物）。
// 字体没换：内置字体会让安装包大 10–20MB，先用系统字体。
// 形象都是这里用代码画的原创图形，不照任何现有作品的角色、商标或美术。
//
// 默认是“天穹”（原来的样子），选别的皮肤存到本机 `ui.skin`。

import 'package:flutter/material.dart';

import '../../l10n/l10n.dart';
import '../../storage.dart';
import '../shell/tokens.dart';

enum AppSkin {
  cosmos('cosmos', '天穹'),
  notes('notes', '音符'),
  robots('robots', '小机器人'),
  tarot('tarot', '塔罗牌'),
  anime('anime', '动漫人物'),
  myth('myth', '古希腊神话');

  const AppSkin(this.code, this._name);

  /// 存到本机时用的值。
  final String code;
  final String _name;

  /// 设置里显示的名字（跟着界面语言）。
  String get label => tr(_name);

  /// 一句话说明，设置里卡片下面显示。
  String get blurb => switch (this) {
    AppSkin.cosmos => tr('文艺复兴的天空和字符画星球（默认）'),
    AppSkin.notes => tr('五线谱和音符，幕僚长是高音谱号'),
    AppSkin.robots => tr('电路板和一群小机器人'),
    AppSkin.tarot => tr('星夜和塔罗牌，员工是一张张牌'),
    AppSkin.anime => tr('粉色天空和原创动漫小人'),
    AppSkin.myth => tr('爱琴海、大理石柱和神话人物'),
  };

  static AppSkin? fromCode(String? code) {
    for (final v in values) {
      if (v.code == code) return v;
    }
    return null;
  }
}

/// 现在的皮肤。默认天穹；设置“外观”里能换，换了存到本机。
final appSkin = ValueNotifier<AppSkin>(AppSkin.cosmos);

/// 单测里打开全部试做皮肤；正式版只开放天穹，其余 5 套暂不上线。
@visibleForTesting
bool debugEnableAllSkins = false;

/// 当前对外开放的主题皮肤列表。
List<AppSkin> get availableSkins => debugEnableAllSkins ? AppSkin.values : const [AppSkin.cosmos];

const _storeKey = 'ui.skin';
SecretStore? _store;

/// 启动时读上次选的皮肤。读不出来或选的是暂未上线的皮肤就回退到天穹。
Future<void> loadSkin(SecretStore store) async {
  _store = store;
  try {
    final saved = AppSkin.fromCode(await store.read(_storeKey));
    appSkin.value = (saved != null && availableSkins.contains(saved)) ? saved : AppSkin.cosmos;
  } catch (e) {
    debugPrint('读不出主题皮肤：$e');
  }
}

/// 换皮肤并存下来（未上线的皮肤忽略）。
Future<void> setSkin(AppSkin skin) async {
  if (!availableSkins.contains(skin)) return;
  appSkin.value = skin;
  try {
    await _store?.write(_storeKey, skin.code);
  } catch (e) {
    debugPrint('存不下主题皮肤：$e');
  }
}

/// 一套皮肤的颜色（背景和形象用的颜料，界面配色另由 [shellFor] 给）。
@immutable
class SkinPalette {
  const SkinPalette({required this.sky, required this.inks, required this.accent, this.lightSky = false});

  /// 背景从上到下的渐变。
  final List<Color> sky;

  /// 形象轮流用的颜色（按员工的形态编号取）。
  final List<Color> inks;

  /// 点缀色（金线、高光）。
  final Color accent;

  /// 背景是浅色的：星球下面的名字改用深色字、白色光晕，不然看不清。
  final bool lightSky;
}

extension SkinPalettes on AppSkin {
  SkinPalette get palette => switch (this) {
    AppSkin.cosmos => const SkinPalette(
      sky: [Color(0xFF2E4A9E), Color(0xFF6B94CC), Color(0xFFB3C9E0)],
      inks: [Color(0xFFE6AD48)],
      accent: Color(0xFFE6AD48),
    ),
    AppSkin.notes => const SkinPalette(
      sky: [Color(0xFF1B1035), Color(0xFF3A1F66), Color(0xFF6B3F8F)],
      inks: [
        Color(0xFFFFC857), Color(0xFFFF6B9A), Color(0xFF7BDFF2), Color(0xFFB28DFF), Color(0xFF9BE564), //
        Color(0xFFFF9F59), Color(0xFF6FA8FF), Color(0xFFF7A1C4), Color(0xFF5EE0C1), Color(0xFFE8E1FF),
      ],
      accent: Color(0xFFFFE29A),
    ),
    AppSkin.robots => const SkinPalette(
      sky: [Color(0xFF0B2230), Color(0xFF0F3444), Color(0xFF15505C)],
      inks: [
        Color(0xFFFFB347), Color(0xFF7FD8D0), Color(0xFFFF7A6B), Color(0xFF9CC6FF), Color(0xFFC7E86B), //
        Color(0xFFE2E8EC), Color(0xFFB79CFF), Color(0xFFFFD86B), Color(0xFF6BE3A3), Color(0xFFFF9CC8),
      ],
      accent: Color(0xFF3FF0D8),
    ),
    AppSkin.tarot => const SkinPalette(
      sky: [Color(0xFF0D0A24), Color(0xFF1E1748), Color(0xFF3A2766)],
      inks: [
        Color(0xFFE9C46A), Color(0xFF9FB4FF), Color(0xFFF4A261), Color(0xFF8ED1C6), Color(0xFFE76F51), //
        Color(0xFFCDB4DB), Color(0xFF90BE6D), Color(0xFFF2CC8F), Color(0xFF84A9C0), Color(0xFFFFE8A3),
      ],
      accent: Color(0xFFD9B25A),
    ),
    AppSkin.anime => const SkinPalette(
      sky: [Color(0xFFFFB3D1), Color(0xFFFFD6E7), Color(0xFFBFE3FF)],
      inks: [
        Color(0xFFFF5C9A), Color(0xFF3D3B6B), Color(0xFFFFB347), Color(0xFF4FB3FF), Color(0xFFB0E57C), //
        Color(0xFFA77BFF), Color(0xFF8B5A3C), Color(0xFFF2F2F2), Color(0xFF2EC4B6), Color(0xFFE63946),
      ],
      accent: Color(0xFFFFF1A8),
      lightSky: true,
    ),
    AppSkin.myth => const SkinPalette(
      sky: [Color(0xFF1F4E79), Color(0xFF3E7CB1), Color(0xFFE8DCC4)],
      inks: [
        Color(0xFFE0A030), Color(0xFF7B8FA6), Color(0xFF2A6F97), Color(0xFFC9B48A), Color(0xFFB5532F), //
        Color(0xFF9DB4C0), Color(0xFF6A4C93), Color(0xFFE6B8A2), Color(0xFF5B8E3E), Color(0xFF8C6A4A),
      ],
      accent: Color(0xFFD4A246),
    ),
  };
}

/// 一套界面配色：浅色和深色。从几种底色推出整套，免得每套皮肤手写 27 个颜色。
Shell _derive({
  required Brightness brightness,
  required Color app,
  required Color panel,
  required Color card,
  required Color ink,
  required Color accent,
  required Color accentText,
  required Color bubbleUser,
  required Color bubbleUserInk,
}) {
  final light = brightness == Brightness.light;
  Color a(Color c, double alpha) => c.withValues(alpha: alpha);
  return Shell(
    app: app,
    panel: panel,
    raised: Color.lerp(card, ink, light ? 0.06 : 0.08)!,
    raisedHover: Color.lerp(card, ink, light ? 0.03 : 0.04)!,
    card: card,
    inset: Color.lerp(card, ink, light ? 0.04 : 0.03)!,
    control: Color.lerp(card, ink, light ? 0.09 : 0.10)!,
    edge: a(ink, light ? 0.08 : 0.06),
    hairline: a(ink, light ? 0.24 : 0.22),
    ink: ink,
    inkSecondary: a(ink, light ? 0.68 : 0.66),
    inkTertiary: a(ink, light ? 0.62 : 0.54),
    accent: accent,
    accentText: accentText,
    composer: light ? Color.lerp(app, Colors.white, 0.7)! : card,
    composerRing: a(ink, light ? 0.12 : 0.10),
    menu: light ? Color.lerp(app, Colors.white, 0.8)! : card,
    menuHover: a(ink, 0.06),
    bubbleUser: bubbleUser,
    bubbleUserInk: bubbleUserInk,
    success: light ? const Color(0xFF007A44) : const Color(0xFF00BA69),
    danger: light ? const Color(0xFFCD2834) : const Color(0xFFFF6463),
    warning: light ? const Color(0xFF9C5B00) : const Color(0xFFE28600),
    notice: a(ink, 0.06),
    scrim: light ? a(ink, 0.2) : const Color(0x80000000),
    floatShadow: light
        ? [BoxShadow(color: a(ink, 0.08), offset: const Offset(0, 4), blurRadius: 12, spreadRadius: -1)]
        : const [],
    popoverShadow: [
      BoxShadow(
        color: light ? a(ink, 0.12) : const Color(0x66000000),
        offset: const Offset(0, 10),
        blurRadius: 28,
        spreadRadius: -12,
      ),
    ],
  );
}

/// 浮空玻璃窗：浅色半透明玻璃，底色带一点皮肤的色调。
Shell _glassFor(Color tint, Color ink, Color accent, Color accentText) {
  Color a(Color c, double alpha) => c.withValues(alpha: alpha);
  final paper = Color.lerp(Colors.white, tint, 0.10)!;
  return Shell(
    app: Color.lerp(const Color(0xFFF6F8FC), tint, 0.08)!,
    panel: const Color(0x00FFFFFF),
    raised: a(paper, 0.8),
    raisedHover: a(paper, 0.4),
    card: a(Color.lerp(paper, tint, 0.06)!, 0.85),
    inset: a(ink, 0.075),
    control: a(ink, 0.12),
    edge: a(ink, 0.07),
    hairline: a(ink, 0.16),
    ink: ink,
    inkSecondary: a(ink, 0.58),
    inkTertiary: a(ink, 0.45),
    accent: accent,
    accentText: accentText,
    composer: a(paper, 0.96),
    composerRing: a(ink, 0.094),
    menu: a(paper, 0.98),
    menuHover: a(ink, 0.05),
    bubbleUser: ink,
    bubbleUserInk: const Color(0xFFF8FAFC),
    success: const Color(0xFF1A9E38),
    danger: const Color(0xFFE0312B),
    warning: const Color(0xFFD97706),
    notice: a(ink, 0.05),
    scrim: a(ink, 0.18),
    floatShadow: [BoxShadow(color: a(ink, 0.08), offset: const Offset(0, 3), blurRadius: 12, spreadRadius: -2)],
    popoverShadow: [BoxShadow(color: a(ink, 0.15), offset: const Offset(0, 12), blurRadius: 32, spreadRadius: -10)],
  );
}

final _shells = <(AppSkin, Brightness), Shell>{};
final _glasses = <AppSkin, Shell>{};

/// 这套皮肤在浅色或深色下的界面配色。天穹就是原来那两套。
Shell shellFor(AppSkin skin, Brightness brightness) {
  if (skin == AppSkin.cosmos) return brightness == Brightness.light ? Shell.light : Shell.dark;
  return _shells.putIfAbsent((skin, brightness), () {
    final light = brightness == Brightness.light;
    return switch (skin) {
      AppSkin.cosmos => throw StateError('unreachable'),
      // 音符：浅色是米黄的谱纸，深色是紫色的夜场。
      AppSkin.notes =>
        light
            ? _derive(
                brightness: brightness,
                app: const Color(0xFFFBF7EF),
                panel: const Color(0xFFF3EDE0),
                card: const Color(0xFFEDE5D6),
                ink: const Color(0xFF221A33),
                accent: const Color(0xFF7A3FD1),
                accentText: const Color(0xFF6A2FC2),
                bubbleUser: const Color(0xFF2E2147),
                bubbleUserInk: const Color(0xFFFFF8EA),
              )
            : _derive(
                brightness: brightness,
                app: const Color(0xFF17122A),
                panel: const Color(0xFF120E22),
                card: const Color(0xFF241C3D),
                ink: const Color(0xFFF3EEFF),
                accent: const Color(0xFF8E5BE8),
                accentText: const Color(0xFFC6A8FF),
                bubbleUser: const Color(0xFF3D2D63),
                bubbleUserInk: const Color(0xFFF7F2FF),
              ),
      // 小机器人：浅色是薄荷白的实验室，深色是青色电路板。
      AppSkin.robots =>
        light
            ? _derive(
                brightness: brightness,
                app: const Color(0xFFF3F8F8),
                panel: const Color(0xFFE9F2F2),
                card: const Color(0xFFE2EDED),
                ink: const Color(0xFF12262E),
                accent: const Color(0xFF0E9C97),
                accentText: const Color(0xFF0B8580),
                bubbleUser: const Color(0xFF15323B),
                bubbleUserInk: const Color(0xFFEFFCFB),
              )
            : _derive(
                brightness: brightness,
                app: const Color(0xFF0C181D),
                panel: const Color(0xFF091317),
                card: const Color(0xFF14262D),
                ink: const Color(0xFFE6F6F5),
                accent: const Color(0xFF17B8AE),
                accentText: const Color(0xFF4FE3D6),
                bubbleUser: const Color(0xFF1D3B44),
                bubbleUserInk: const Color(0xFFE6F6F5),
              ),
      // 塔罗牌：浅色是羊皮纸，深色是靛蓝星夜和金。
      AppSkin.tarot =>
        light
            ? _derive(
                brightness: brightness,
                app: const Color(0xFFF7F0E1),
                panel: const Color(0xFFEFE5D0),
                card: const Color(0xFFE9DDC4),
                ink: const Color(0xFF2A1E3A),
                accent: const Color(0xFF9A6A1F),
                accentText: const Color(0xFF85581A),
                bubbleUser: const Color(0xFF2A1E3A),
                bubbleUserInk: const Color(0xFFF7EBCF),
              )
            : _derive(
                brightness: brightness,
                app: const Color(0xFF130F26),
                panel: const Color(0xFF0E0B1D),
                card: const Color(0xFF211B3D),
                ink: const Color(0xFFF2E9D2),
                accent: const Color(0xFFB8872F),
                accentText: const Color(0xFFE2C074),
                bubbleUser: const Color(0xFF3A2E5C),
                bubbleUserInk: const Color(0xFFF7EBCF),
              ),
      // 动漫人物：浅色是樱粉，深色是夜里的紫红霓虹。
      AppSkin.anime =>
        light
            ? _derive(
                brightness: brightness,
                app: const Color(0xFFFFF7FA),
                panel: const Color(0xFFFFEEF5),
                card: const Color(0xFFFCE6EF),
                ink: const Color(0xFF2E1E30),
                accent: const Color(0xFFE8467F),
                accentText: const Color(0xFFD12E6B),
                bubbleUser: const Color(0xFF3B2442),
                bubbleUserInk: const Color(0xFFFFF4F8),
              )
            : _derive(
                brightness: brightness,
                app: const Color(0xFF1D1324),
                panel: const Color(0xFF170F1D),
                card: const Color(0xFF2B1D35),
                ink: const Color(0xFFFFF0F6),
                accent: const Color(0xFFE8467F),
                accentText: const Color(0xFFFF8DB8),
                bubbleUser: const Color(0xFF4A2E55),
                bubbleUserInk: const Color(0xFFFFF0F6),
              ),
      // 古希腊神话：浅色是大理石和陶土红，深色是夜里的爱琴海。
      AppSkin.myth =>
        light
            ? _derive(
                brightness: brightness,
                app: const Color(0xFFF8F5EF),
                panel: const Color(0xFFF0EBE1),
                card: const Color(0xFFE9E3D6),
                ink: const Color(0xFF1F2430),
                accent: const Color(0xFFB5532F),
                accentText: const Color(0xFFA2451F),
                bubbleUser: const Color(0xFF1F3A5A),
                bubbleUserInk: const Color(0xFFF8F5EF),
              )
            : _derive(
                brightness: brightness,
                app: const Color(0xFF10161F),
                panel: const Color(0xFF0C1118),
                card: const Color(0xFF1A2330),
                ink: const Color(0xFFF1ECE2),
                accent: const Color(0xFFC4623A),
                accentText: const Color(0xFFF0946A),
                bubbleUser: const Color(0xFF24476B),
                bubbleUserInk: const Color(0xFFF1ECE2),
              ),
    };
  });
}

/// 这套皮肤的浮空玻璃窗配色。
Shell glassFor(AppSkin skin) {
  if (skin == AppSkin.cosmos) return Shell.glass;
  return _glasses.putIfAbsent(skin, () {
    final s = shellFor(skin, Brightness.light);
    return _glassFor(skin.palette.sky.first, s.ink, s.accent, s.accentText);
  });
}
