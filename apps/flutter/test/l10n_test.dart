// 界面语言（lib/src/l10n/）：对照表齐不齐、占位符对不对、设置里能切换。

import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/l10n/en.dart';
import 'package:ip_app/src/l10n/l10n.dart';

import 'harness.dart';

/// 要查的文件：App 的全部代码，每句中文都要在 en.dart 里有英文。
List<File> _covered() =>
    Directory('lib')
        .listSync(recursive: true)
        .whereType<File>()
        .where((f) => f.path.endsWith('.dart'))
        // 对照表本身，和从 Rust 生成的协议类型（只有注释是中文）。
        .where((f) => !f.uri.pathSegments.contains('l10n') && !f.path.endsWith('wire.dart'))
        .toList();

final _cjk = RegExp(r'[\u3000-\u303f\u4e00-\u9fff\uff00-\uffef]');
final _placeholder = RegExp(r'\{(\w+)\}');

/// 一行里的单行字符串字面量（不含引号），插值 ${...} 里套着的字符串也算。
/// 只为这个测试用：不处理三引号的多行字符串。
List<String> _literals(String line) {
  final out = <String>[];
  var i = 0;
  while (i < line.length) {
    final c = line[i];
    if (c == '/' && line.startsWith('//', i)) break;
    if (c != "'" && c != '"') {
      i++;
      continue;
    }
    final raw = i > 0 && line[i - 1] == 'r';
    final buf = StringBuffer();
    var j = i + 1;
    while (j < line.length && line[j] != c) {
      if (line[j] == r'\' && !raw) {
        // 字面量里的 \n 等转义按 Dart 的意思还原，好和 en.dart 的键比较。
        final next = j + 1 < line.length ? line[j + 1] : '';
        buf.write(switch (next) {
          'n' => '\n',
          't' => '\t',
          _ => next,
        });
        j += 2;
        continue;
      }
      if (line[j] == r'$' && !raw && j + 1 < line.length && line[j + 1] == '{') {
        var depth = 1;
        var k = j + 2;
        while (k < line.length && depth > 0) {
          if (line[k] == '{') depth++;
          if (line[k] == '}') depth--;
          k++;
        }
        out.addAll(_literals(line.substring(j + 2, k - 1)));
        buf.write(r'${}');
        j = k;
        continue;
      }
      if (line[j] == r'$' && !raw && j + 1 < line.length && RegExp(r'[A-Za-z_]').hasMatch(line[j + 1])) {
        // 简单插值 $name。
        buf.write(r'${}');
        j++;
        while (j < line.length && RegExp(r'\w').hasMatch(line[j])) {
          j++;
        }
        continue;
      }
      buf.write(line[j]);
      j++;
    }
    out.add(buf.toString());
    i = j + 1;
  }
  return out;
}

/// 接入文件里所有界面上的中文字面量（跳过注释和 debugPrint 日志）。
Map<String, String> _chineseLiterals() {
  final found = <String, String>{};
  for (final f in _covered()) {
    final lines = f.readAsLinesSync();
    for (var n = 0; n < lines.length; n++) {
      final line = lines[n];
      // 行尾写了“l10n: 不翻译”的（正则、分隔符）跳过。
      if (line.trimLeft().startsWith('//') || line.contains('debugPrint(') || line.contains('l10n: 不翻译')) continue;
      for (final lit in _literals(line)) {
        if (_cjk.hasMatch(lit.replaceAll(r'${}', ''))) found.putIfAbsent(lit, () => '${f.path}:${n + 1}');
      }
    }
  }
  return found;
}

Set<String> _names(String s) => {for (final m in _placeholder.allMatches(s)) m.group(1)!};

void main() {
  tearDown(() => appLanguage.value = AppLanguage.zh);

  test('接入的文件里每句中文都有英文，而且没有用插值拼的中文', () {
    final missing = <String>[];
    for (final MapEntry(key: lit, value: where) in _chineseLiterals().entries) {
      // 带 ${} 的中文没法查表：要写成 tr('… {名字} …', {'名字': 值})。
      if (lit.contains(r'${}')) {
        missing.add('$where 插值拼的中文，改成占位符：$lit');
      } else if (!en.containsKey(lit)) {
        missing.add('$where 缺英文：$lit');
      }
    }
    expect(missing, isEmpty, reason: missing.join('\n'));
  });

  test('对照表里没有用不到的句子', () {
    final used = _chineseLiterals().keys.toSet();
    final unused = en.keys.where((k) => !used.contains(k)).toList();
    expect(unused, isEmpty, reason: unused.join('\n'));
  });

  test('中英两边的占位符一样，英文里没有漏翻的中文', () {
    final bad = <String>[];
    en.forEach((zh, text) {
      if (_names(zh).length != _names(text).length || !_names(zh).containsAll(_names(text))) {
        bad.add('占位符不一致：$zh → $text');
      }
      if (_cjk.hasMatch(text)) bad.add('英文里有中文：$zh → $text');
    });
    expect(bad, isEmpty, reason: bad.join('\n'));
  });

  test('tr 按语言查表、填占位符；表里没有的原样显示', () {
    expect(tr('新对话'), '新对话');
    expect(tr('还剩 ~{m} 分钟', {'m': 5}), '还剩 ~5 分钟');
    appLanguage.value = AppLanguage.en;
    expect(tr('新对话'), 'New chat');
    expect(tr('还剩 ~{m} 分钟', {'m': 5}), '~5 min left');
    expect(tr('主机发来的岗位名'), '主机发来的岗位名');
    expect(tr('缺 {x}'), '缺 {x}');
  });

  test('选过的语言存在本机，下次启动读回来', () async {
    final h = Harness();
    await loadLanguage(h.secrets);
    expect(appLanguage.value, AppLanguage.zh);
    await setLanguage(AppLanguage.en);
    expect(h.secrets.values['ui.language'], 'en');
    appLanguage.value = AppLanguage.zh;
    await loadLanguage(h.secrets);
    expect(appLanguage.value, AppLanguage.en);
  });

  testWidgets('设置“外观”里换成 English，整个外壳跟着换，换回中文也行', (tester) async {
    final h = Harness();
    await h.savePaired();
    await h.start(tester, size: const Size(1280, 800));

    await tester.tap(find.byTooltip('我'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('外观'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('language-en')));
    await tester.pumpAndSettle();

    expect(appLanguage.value, AppLanguage.en);
    // 设置弹窗没关，左边分类和标题都换成英文。
    expect(find.text('General'), findsOneWidget);
    expect(find.text('Appearance'), findsWidgets);
    expect(find.text('通用'), findsNothing);
    // 弹窗后面的外壳也换了：左下角的“我”。
    expect(find.byTooltip('Me'), findsWidgets);
    expect(tester.widget<MaterialApp>(find.byType(MaterialApp)).locale, const Locale('en', 'US'));

    await tester.tap(find.byKey(const ValueKey('language-zh')));
    await tester.pumpAndSettle();
    expect(find.text('通用'), findsOneWidget);
    expect(find.byTooltip('我'), findsWidgets);

    await h.stop(tester);
  });
}
