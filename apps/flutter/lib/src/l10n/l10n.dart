// 界面语言（中文、英文）。
//
// 做法像 gettext：代码里照旧写中文原文，外面包一层 tr()，英文版查 en.dart 里的对照表。
// 这样中文界面的代码读起来和以前一样，加一句话只要在 en.dart 补一行。
//   tr('新对话')
//   tr('有 {n} 条消息等你分派', {'n': count})
// 占位符写成 {名字}，中文和英文里都用同一个名字。对照表里没有的原文原样显示中文，
// test/l10n_test.dart 会检查已经接入的文件里每句中文都有英文。

import 'package:flutter/widgets.dart';

import '../product.dart';
import '../storage.dart';
import 'en.dart';

enum AppLanguage {
  zh('zh', '中文', Locale('zh', 'CN')),
  en('en', 'English', Locale('en', 'US'));

  const AppLanguage(this.code, this.nativeName, this.locale);

  /// 存到本机时用的值。
  final String code;

  /// 设置里显示的名字，两种语言下都用它自己的写法。
  final String nativeName;
  final Locale locale;

  static AppLanguage? fromCode(String? code) {
    for (final v in values) {
      if (v.code == code) return v;
    }
    return null;
  }
}

/// 现在的界面语言。默认中文；设置“外观”里能换，换了存到本机。
final appLanguage = ValueNotifier<AppLanguage>(AppLanguage.zh);

const _storeKey = 'ui.language';
SecretStore? _store;

/// 启动时读上次选的语言。读不出来（没选过、存储用不了）就用中文。
Future<void> loadLanguage(SecretStore store) async {
  _store = store;
  try {
    final saved = AppLanguage.fromCode(await store.read(_storeKey));
    if (saved != null) appLanguage.value = saved;
  } catch (e) {
    debugPrint('读不出界面语言：$e');
  }
}

/// 换语言并存下来。
Future<void> setLanguage(AppLanguage lang) async {
  appLanguage.value = lang;
  try {
    await _store?.write(_storeKey, lang.code);
  } catch (e) {
    debugPrint('存不下界面语言：$e');
  }
}

/// 把中文原文换成现在语言的文字，再填上占位符。
String tr(String zh, [Map<String, Object?> args = const {}]) {
  final text = appLanguage.value == AppLanguage.en ? (en[zh] ?? zh) : zh;
  if (args.isEmpty) return text;
  return text.replaceAllMapped(_placeholder, (m) {
    final key = m.group(1)!;
    return args.containsKey(key) ? '${args[key]}' : m.group(0)!;
  });
}

/// 界面里写的 App 名字，跟着界面语言。
String get appName => appLanguage.value == AppLanguage.en ? kProductFileName : kProductName;

final _placeholder = RegExp(r'\{(\w+)\}');

/// 换了语言后让整棵树重建一遍（像热重载），打开着的面板和输入不丢。
/// tr() 不依赖 BuildContext，所以不能靠 InheritedWidget 通知，只能这样整体标脏。
void rebuildAll(BuildContext context) {
  void mark(Element e) {
    e.markNeedsBuild();
    e.visitChildren(mark);
  }

  (context as Element).visitChildren(mark);
}
