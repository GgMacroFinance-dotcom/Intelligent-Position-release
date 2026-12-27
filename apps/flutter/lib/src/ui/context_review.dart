// 本机模式的“审核”按钮（docs/ip/desktop.md 8.3）：员工提的团队上下文修改，在系统浏览器里的审核页批准。

import 'package:flutter/material.dart';

import '../l10n/l10n.dart';
import '../protocol/client.dart';
import 'common.dart';

class ContextReviewButton extends StatefulWidget {
  const ContextReviewButton({super.key});

  @override
  State<ContextReviewButton> createState() => _ContextReviewButtonState();
}

class _ContextReviewButtonState extends State<ContextReviewButton> {
  bool _busy = false;

  Future<void> _open() async {
    setState(() => _busy = true);
    try {
      // 地址里有一次性登录码：每次点都新要一个，马上打开，报错时也不把地址写出来。
      final state = AppScope.read(context);
      final uri = Uri.parse(await state.contextReviewUrl());
      if (!await state.openInBrowser(uri)) throw RequestError(tr('系统没有打开浏览器'));
    } on RequestError catch (e) {
      if (mounted) showError(context, tr('打不开审核页：{e}', {'e': e}));
    } catch (_) {
      if (mounted) showError(context, tr('打不开审核页：{e}', {'e': tr('系统没有打开浏览器')}));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => OutlinedButton(
    key: const ValueKey('context-review'),
    onPressed: _busy || !AppScope.of(context).connected ? null : _open,
    child: Text(tr('审核')),
  );
}
