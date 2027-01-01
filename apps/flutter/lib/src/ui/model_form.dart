// 选模型、填 key、“试一下”（docs/ip/desktop.md 第 7 节第 1 步）。引导页和“设置 → 通用”共用。

import 'package:flutter/material.dart';

import '../desktop/model_setup.dart';
import '../desktop/pricing.dart';
import '../l10n/l10n.dart';
import '../storage.dart';
import 'common.dart';
import 'pricing.dart';

class ModelForm extends StatefulWidget {
  const ModelForm({super.key, required this.submitLabel, this.initial, this.onDone});

  final String submitLabel;

  /// 现在用的；改的时候 key 留空就是不换。
  final ModelSetup? initial;

  /// 存好、交给内核以后调。
  final VoidCallback? onDone;

  @override
  State<ModelForm> createState() => _ModelFormState();
}

class _ModelFormState extends State<ModelForm> {
  late ModelProvider _provider = widget.initial?.provider ?? modelProviders.first;
  late final _url = TextEditingController(text: _provider.custom ? widget.initial?.baseUrl : '');
  late final _model = TextEditingController(text: widget.initial?.model ?? _provider.model);
  final _key = TextEditingController();
  bool _showKey = false;
  bool _trusted = false;
  bool _busy = false;
  bool _reviewing = false;

  /// 试过、成了的那一份；改了任何一项就不算数。
  bool _passed = false;
  String? _error;

  /// 试了没成：可以先不管，接着往下走。
  bool _testFailed = false;

  /// 安全存储用不了时等人决定的那一份。
  ModelSetup? _unsaved;

  @override
  void dispose() {
    _url.dispose();
    _model.dispose();
    _key.dispose();
    super.dispose();
  }

  void _changed() => setState(() {
    _passed = false;
    _error = null;
    _testFailed = false;
    _unsaved = null;
  });

  ModelSetup? _stored(ModelProvider provider) =>
      AppScope.read(context).localModels.where((m) => m.provider == provider).firstOrNull ??
      (widget.initial?.provider == provider ? widget.initial : null);

  void _choose(ModelProvider p) {
    if (p == _provider) return;
    _provider = p;
    // key 是给上一家的，不能带去下一家。
    _key.clear();
    final saved = _stored(p);
    _model.text = saved?.model ?? p.model;
    _url.text = p.custom ? saved?.baseUrl ?? '' : '';
    _trusted = false;
    _changed();
  }

  /// 换了地址就不沿用以前的 key：不能把它发给另一台主机。
  String _keptKey() {
    final old = _stored(_provider);
    if (old == null || old.provider != _provider) return '';
    if (!_provider.custom) return old.key;
    try {
      final now = ModelSetup.parse(_provider, url: _url.text, model: old.model);
      return now.baseUrl == old.baseUrl ? old.key : '';
    } on FormatException {
      return '';
    }
  }

  ModelSetup? _read() {
    try {
      final setup = ModelSetup.parse(
        _provider,
        url: _url.text,
        model: _model.text,
        key: _key.text.trim().isEmpty ? _keptKey() : _key.text,
      );
      if (setup.needsTrust && !_trusted) throw FormatException(tr('这个地址会明文传 key 和消息，先勾“我信任这个网络”'));
      return setup;
    } on FormatException catch (e) {
      setState(() => _error = e.message);
      return null;
    }
  }

  Future<void> _test({bool thenSave = false}) async {
    _changed();
    final setup = _read();
    if (setup == null) return;
    setState(() => _busy = true);
    String? error;
    try {
      await AppScope.read(context).modelTester(setup);
    } catch (e) {
      error = '$e';
    }
    if (!mounted) return;
    setState(() {
      _busy = false;
      _passed = error == null;
      _testFailed = error != null;
      _error = error;
    });
    if (thenSave && error == null) await _save();
  }

  Future<void> _save({bool once = false}) async {
    final setup = _read();
    if (setup == null) return;
    setState(() => _busy = true);
    try {
      final saved = await AppScope.read(context).useModel(
        setup,
        once: once,
        review: (view) async {
          if (!mounted) return null;
          setState(() => _reviewing = true);
          try {
            return await editPrices(context, view, switching: true);
          } finally {
            if (mounted) setState(() => _reviewing = false);
          }
        },
      );
      if (mounted && saved) widget.onDone?.call();
    } on PricingProblem catch (e) {
      if (mounted) {
        setState(() {
          _testFailed = false;
          _unsaved = null;
          _error = e.message;
        });
      }
    } catch (e) {
      if (mounted) {
        setState(() {
          _testFailed = false;
          _unsaved = setup;
          _error = storageProblem(tr('系统的安全存储用不了，key 没存。'), e);
        });
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final p = _provider;
    final muted = TextStyle(color: theme.hintColor, fontSize: 13);
    final linux = theme.platform == TargetPlatform.linux;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Wrap(
          spacing: 8,
          runSpacing: 8,
          children: [
            for (final o in modelProviders)
              ChoiceChip(
                key: ValueKey('provider-${o.id}'),
                label: Text(o.verified ? tr(o.label) : tr('{name} · 未验证', {'name': tr(o.label)})),
                selected: o == p,
                onSelected: _busy ? null : (_) => _choose(o),
              ),
          ],
        ),
        if (!p.verified) ...[const SizedBox(height: 8), Text(tr('还没有用它的真实服务跑过数字员工，可能有不兼容的地方。'), style: muted)],
        const SizedBox(height: 16),
        if (p.custom) ...[
          TextField(
            key: const ValueKey('model-url'),
            controller: _url,
            enabled: !_busy,
            autocorrect: false,
            keyboardType: TextInputType.url,
            decoration: InputDecoration(
              labelText: tr('接口地址'),
              hintText: 'https://api.example.com/v1',
              border: const OutlineInputBorder(),
            ),
            onChanged: (_) => _changed(),
          ),
          if (urlNeedsTrust(_url.text)) ...[
            const SizedBox(height: 8),
            Text(tr('这个地址不是 HTTPS，key 和消息会明文经过网络。'), style: TextStyle(color: theme.colorScheme.error)),
            CheckboxListTile(
              key: const ValueKey('model-trust'),
              contentPadding: EdgeInsets.zero,
              value: _trusted,
              onChanged: _busy ? null : (v) => setState(() => _trusted = v ?? false),
              title: Text(tr('我信任这个网络')),
            ),
          ],
          const SizedBox(height: 12),
        ],
        // Ollama 不要 key，不问。
        if (p.keyRequired || p.custom)
          TextField(
            key: const ValueKey('model-key'),
            controller: _key,
            enabled: !_busy,
            obscureText: !_showKey,
            autocorrect: false,
            enableSuggestions: false,
            decoration: InputDecoration(
              labelText: p.keyRequired ? tr('模型 key') : tr('模型 key（没有就不填）'),
              helperText: _keptKey().isEmpty ? tr('存在系统的安全存储里，只发给这家服务商') : tr('已经存过，不改就留空'),
              border: const OutlineInputBorder(),
              suffixIcon: IconButton(
                tooltip: _showKey ? tr('隐藏') : tr('显示'),
                onPressed: () => setState(() => _showKey = !_showKey),
                icon: Icon(_showKey ? Icons.visibility_off_outlined : Icons.visibility_outlined, size: 18),
              ),
            ),
            onChanged: (_) => _changed(),
            onSubmitted: (_) => _busy ? null : _test(thenSave: true),
          ),
        if (p.keyPage case final page?)
          Align(
            alignment: Alignment.centerLeft,
            child: TextButton(
              onPressed: () => openExternal(context, page),
              child: Text(p.keyRequired ? tr('去申请 key') : tr('去下载 Ollama')),
            ),
          ),
        const SizedBox(height: 12),
        TextField(
          key: const ValueKey('model-name'),
          controller: _model,
          enabled: !_busy,
          autocorrect: false,
          decoration: InputDecoration(
            labelText: tr('模型'),
            hintText: p.modelHint.isEmpty ? null : tr(p.modelHint),
            border: const OutlineInputBorder(),
          ),
          onChanged: (_) => _changed(),
        ),
        if (AppScope.of(context).unpriced('${p.id}/${_model.text.trim()}')) ...[
          const SizedBox(height: 8),
          Text(
            tr('{app} 没有这个模型的价格：花费算不出来，岗位的每日预算也不生效。要控制花费，去服务商那边设上限。', {'app': appName}),
            key: const ValueKey('model-unpriced'),
            style: muted,
          ),
        ],
        const SizedBox(height: 12),
        if (_busy && !_reviewing)
          const LinearProgressIndicator()
        else if (_passed && _error == null)
          Text(
            tr('可以用'),
            key: const ValueKey('model-ok'),
            style: TextStyle(color: theme.colorScheme.primary),
          ),
        if (_error case final error?)
          SelectableText(
            error,
            key: const ValueKey('model-error'),
            style: TextStyle(color: theme.colorScheme.error),
          ),
        if (_unsaved != null) ...[
          if (linux) ...[const SizedBox(height: 4), Text(tr('Linux 上要装 GNOME 钥匙串或 KWallet，并且登录后已经解锁。'), style: muted)],
          Align(
            alignment: Alignment.centerLeft,
            child: TextButton(
              key: const ValueKey('model-once'),
              onPressed: _busy ? null : () => _save(once: true),
              child: Text(tr('这次先用，不存；下次打开再填')),
            ),
          ),
        ],
        const SizedBox(height: 12),
        Row(
          children: [
            OutlinedButton(key: const ValueKey('model-test'), onPressed: _busy ? null : _test, child: Text(tr('试一下'))),
            const SizedBox(width: 12),
            FilledButton(
              key: const ValueKey('model-save'),
              onPressed: _busy ? null : () => _passed ? _save() : _test(thenSave: true),
              child: Text(widget.submitLabel),
            ),
            if (_testFailed) ...[
              const SizedBox(width: 4),
              Flexible(
                child: TextButton(
                  key: const ValueKey('model-skip-test'),
                  onPressed: _busy ? null : _save,
                  child: Text(tr('先不管，继续')),
                ),
              ),
            ],
          ],
        ),
        const SizedBox(height: 8),
        Text(tr('会先发一次最小的请求看看通不通，费用几乎为零。'), style: muted),
      ],
    );
  }
}

/// 设置里、内核缺 key 起不来时改模型的框。
Future<void> showModelForm(BuildContext context, {ModelSetup? initial, bool add = false}) => showDialog<void>(
  context: context,
  builder: (context) => AlertDialog(
    title: Text(add ? tr('配置模型端点') : tr('换模型或 key')),
    content: SizedBox(
      width: 480,
      child: SingleChildScrollView(
        child: ModelForm(
          submitLabel: tr('保存并重启内核'),
          initial: add ? null : initial ?? AppScope.read(context).model,
          onDone: () => Navigator.pop(context),
        ),
      ),
    ),
    actions: [TextButton(onPressed: () => Navigator.pop(context), child: Text(tr('取消')))],
  ),
);
