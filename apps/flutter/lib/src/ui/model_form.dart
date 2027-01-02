// 选模型、填 key、“试一下”（docs/ip/desktop.md 第 7 节第 1 步）。引导页和“设置 → 通用”共用。

import 'package:flutter/material.dart';

import '../desktop/model_setup.dart';
import '../desktop/pricing.dart';
import '../l10n/l10n.dart';
import '../storage.dart';
import 'common.dart';
import 'pricing.dart';

class ModelForm extends StatefulWidget {
  const ModelForm({
    super.key,
    required this.submitLabel,
    this.initial,
    this.add = false,
    this.showEndpoint = false,
    this.onDone,
  });

  final String submitLabel;

  /// 现在用的；改的时候 key 留空就是不换。
  final ModelSetup? initial;

  /// 新增独立端点：不沿用已有端点的 key，也不覆盖已有端点。
  final bool add;

  /// 显示端点名输入框和默认模型开关（引导页保持精简，设置里打开）。
  final bool showEndpoint;

  /// 存好、交给内核以后调。
  final VoidCallback? onDone;

  @override
  State<ModelForm> createState() => _ModelFormState();
}

class _ModelFormState extends State<ModelForm> {
  late ModelProvider _provider;
  late final TextEditingController _endpoint;
  late final TextEditingController _url;
  late final TextEditingController _model;
  final _key = TextEditingController();
  late String _api;
  bool _endpointEdited = false;
  late bool _makeDefault;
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

  ModelSetup? get _editing => widget.add ? null : widget.initial;

  @override
  void initState() {
    super.initState();
    final state = AppScope.read(context);
    final initial = _editing;
    _provider = initial?.provider ?? modelProviders.first;
    _api = initial?.api ?? _provider.api;
    final suggested = widget.showEndpoint
        ? ModelSetup.suggestEndpoint(_provider, state.localModels.map((m) => m.endpoint))
        : _provider.id;
    _endpoint = TextEditingController(text: initial?.endpoint ?? suggested);
    _url = TextEditingController(text: _provider.custom ? initial?.baseUrl ?? '' : '');
    _model = TextEditingController(text: initial?.model ?? _provider.model);
    _makeDefault = widget.add || initial == null || state.model?.endpoint == initial.endpoint;
  }

  @override
  void dispose() {
    _endpoint.dispose();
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

  String _effectiveEndpoint() => widget.showEndpoint ? _endpoint.text.trim() : _provider.id;

  void _choose(ModelProvider p) {
    if (p == _provider) return;
    _provider = p;
    _api = p.api;
    // key 是给上一家的，不能带去下一家。
    _key.clear();
    final initial = _editing;
    final sameInitial = initial != null && initial.provider == p;
    _model.text = sameInitial ? initial.model : p.model;
    _url.text = p.custom ? (sameInitial ? initial.baseUrl : '') : '';
    if (sameInitial) _api = initial.api;
    if (!_endpointEdited) {
      if (sameInitial) {
        _endpoint.text = initial.endpoint;
      } else if (widget.showEndpoint) {
        final replacing = initial?.endpoint;
        final existing = [
          for (final m in AppScope.read(context).localModels)
            if (m.endpoint != replacing) m.endpoint,
        ];
        _endpoint.text = ModelSetup.suggestEndpoint(p, existing);
      } else {
        _endpoint.text = p.id;
      }
    }
    _trusted = false;
    _changed();
  }

  /// 只沿用正在编辑的这一个端点的 key；新增独立端点或换了地址都不沿用，免得把 key 发给别处。
  String _keptKey() {
    final old = _editing;
    if (old == null || old.provider != _provider) return '';
    if (!_provider.custom) return old.key;
    try {
      final now = ModelSetup.parse(_provider, endpoint: old.endpoint, url: _url.text, model: old.model, api: _api);
      return now.baseUrl == old.baseUrl ? old.key : '';
    } on FormatException {
      return '';
    }
  }

  ModelSetup? _read() {
    try {
      final setup = ModelSetup.parse(
        _provider,
        endpoint: _effectiveEndpoint(),
        url: _url.text,
        model: _model.text,
        api: _api,
        key: _key.text.trim().isEmpty ? _keptKey() : _key.text,
      );
      final replacing = _editing?.endpoint;
      final models = AppScope.read(context).localModels;
      final conflict = models.any((m) => m.endpoint == setup.endpoint && m.endpoint != replacing);
      if (conflict) throw FormatException(tr('端点名 {name} 已存在，请换一个名字', {'name': setup.endpoint}));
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
        replacingEndpoint: _editing?.endpoint,
        makeDefault: _makeDefault,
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
    final state = AppScope.of(context);
    final theme = Theme.of(context);
    final p = _provider;
    final muted = TextStyle(color: theme.hintColor, fontSize: 13);
    final linux = theme.platform == TargetPlatform.linux;
    final canToggleDefault =
        widget.showEndpoint &&
        state.localModels.isNotEmpty &&
        (widget.add || (_editing != null && state.model?.endpoint != _editing!.endpoint));
    final slotPreview = '${_effectiveEndpoint().isEmpty ? p.id : _effectiveEndpoint()}/${_model.text.trim()}';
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
        if (widget.showEndpoint) ...[
          TextField(
            key: const ValueKey('model-endpoint'),
            controller: _endpoint,
            enabled: !_busy,
            autocorrect: false,
            decoration: InputDecoration(
              labelText: tr('端点名'),
              helperText: tr('岗位里写成 <端点名>/<模型>，同一服务商可配多个独立端点'),
              border: const OutlineInputBorder(),
            ),
            onChanged: (v) {
              _endpointEdited = v.trim().isNotEmpty;
              _changed();
            },
          ),
          const SizedBox(height: 12),
        ],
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
          const SizedBox(height: 8),
          Wrap(
            spacing: 8,
            runSpacing: 8,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Text(tr('接口协议'), style: muted),
              for (final (id, label) in [(chatApi, 'Chat Completions'), (responsesApi, 'Responses')])
                ChoiceChip(
                  key: ValueKey('api-$id'),
                  label: Text(label),
                  selected: _api == id,
                  onSelected: _busy
                      ? null
                      : (_) {
                          if (_api == id) return;
                          _api = id;
                          _changed();
                        },
                ),
            ],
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
        if (canToggleDefault)
          CheckboxListTile(
            key: const ValueKey('model-make-default'),
            contentPadding: EdgeInsets.zero,
            value: _makeDefault,
            onChanged: _busy ? null : (v) => setState(() => _makeDefault = v ?? false),
            title: Text(tr('设为本机默认模型')),
          ),
        if (p.id != 'ollama' && state.unpriced(slotPreview)) ...[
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
    title: Text(add ? tr('配置模型端点') : (initial != null ? tr('编辑模型端点') : tr('换模型或 key'))),
    content: SizedBox(
      width: 480,
      child: SingleChildScrollView(
        child: ModelForm(
          submitLabel: tr('保存并重启内核'),
          initial: add ? null : initial ?? AppScope.read(context).model,
          add: add,
          showEndpoint: true,
          onDone: () => Navigator.pop(context),
        ),
      ),
    ),
    actions: [TextButton(onPressed: () => Navigator.pop(context), child: Text(tr('取消')))],
  ),
);
