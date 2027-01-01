import 'package:flutter/material.dart';

import '../desktop/pricing.dart';
import '../l10n/l10n.dart';
import 'common.dart';

Future<PriceChanges?> editPrices(BuildContext context, Pricing view, {bool switching = false, bool readOnly = false}) =>
    showDialog<PriceChanges>(
      context: context,
      builder: (_) => _Prices(view: view, switching: switching, readOnly: readOnly),
    );

class _Prices extends StatefulWidget {
  const _Prices({required this.view, required this.switching, required this.readOnly});
  final Pricing view;
  final bool switching;
  final bool readOnly;
  @override
  State<_Prices> createState() => _PricesState();
}

class _PricesState extends State<_Prices> {
  final _form = GlobalKey<FormState>();
  final _changes = <String, Rates?>{};
  final _free = <String>{};

  Widget _field(String slot, String field, String label, {bool optional = false}) {
    final original = widget.view.prices[slot];
    return TextFormField(
      key: ValueKey('rate-$field-$slot'),
      initialValue: original?[field]?.toString(),
      keyboardType: const TextInputType.numberWithOptions(decimal: true),
      decoration: InputDecoration(
        labelText: label,
        hintText: optional ? tr('同输入价') : null,
        isDense: true,
        border: const OutlineInputBorder(),
      ),
      validator: (s) {
        final text = s!.trim();
        if (optional && text.isEmpty) return null;
        final v = double.tryParse(text);
        return v != null && v.isFinite && v >= 0 ? null : tr('请填非负有限数字');
      },
      onSaved: (s) {
        final price = _changes[slot] ??= {};
        final text = s!.trim();
        if (text.isNotEmpty) price[field] = double.parse(text);
      },
    );
  }

  void _submit() {
    if (!_form.currentState!.validate()) return;
    _changes.clear();
    _form.currentState!.save();
    for (final name in _reset) {
      _changes[name] = null;
    }
    final zero = _changes.entries
        .where((e) => e.value != null && e.value!.values.every((n) => n == 0))
        .map((e) => e.key)
        .toSet();
    if (zero.isNotEmpty && !_free.containsAll(zero)) {
      setState(() => _zero = zero);
      return;
    }
    Navigator.pop(context, _changes);
  }

  Set<String> _zero = {};
  final _reset = <String>{};
  final _editing = <String>{};

  @override
  Widget build(BuildContext context) {
    final view = widget.view;
    final slots = widget.switching ? view.missing.keys : {...view.missing.keys, ...view.prices.keys};
    final names = {for (final r in AppScope.of(context).roles) r.id: r.name ?? r.id};
    return AlertDialog(
      title: Text(widget.switching ? tr('切换前补齐价格') : tr('模型价格与预算')),
      content: SizedBox(
        width: 520,
        child: SingleChildScrollView(
          child: Form(
            key: _form,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(
                  widget.readOnly
                      ? tr('美元 / 百万 token。价格由主机的 ip.yaml 管理。')
                      : tr('美元 / 百万 token。缓存价格留空时按输入价计算。修改后重启本机内核，已记费用不变。'),
                ),
                if (view.budgets.isNotEmpty) ...[
                  const SizedBox(height: 12),
                  Text(tr('每日预算（美元）'), style: Theme.of(context).textTheme.titleSmall),
                  for (final b in view.budgets.entries) Text('${names[b.key] ?? b.key}  ·  ${b.value}'),
                ],
                for (final slot in slots) ...[
                  const SizedBox(height: 18),
                  Text(slot, style: Theme.of(context).textTheme.titleSmall),
                  if (view.missing[slot] case final roles?)
                    Text(
                      tr('缺价将影响每日预算：{roles}', {'roles': roles.map((r) => names[r] ?? r).join('、')}),
                      style: TextStyle(color: Theme.of(context).colorScheme.error),
                    ),
                  if (_reset.contains(slot))
                    TextButton(onPressed: () => setState(() => _reset.remove(slot)), child: Text(tr('撤销移除')))
                  else if (view.missing.containsKey(slot) || _editing.contains(slot)) ...[
                    const SizedBox(height: 12),
                    Row(
                      children: [
                        Expanded(child: _field(slot, 'input', tr('输入'))),
                        const SizedBox(width: 10),
                        Expanded(child: _field(slot, 'output', tr('输出'))),
                      ],
                    ),
                    const SizedBox(height: 12),
                    Row(
                      children: [
                        Expanded(child: _field(slot, 'cached_input', tr('缓存读取'), optional: true)),
                        const SizedBox(width: 10),
                        Expanded(child: _field(slot, 'cache_write', tr('缓存写入'), optional: true)),
                      ],
                    ),
                    if (_zero.contains(slot))
                      CheckboxListTile(
                        contentPadding: EdgeInsets.zero,
                        title: Text(tr('确认该模型免费，调用不会扣减预算')),
                        value: _free.contains(slot),
                        onChanged: (v) => setState(() => v == true ? _free.add(slot) : _free.remove(slot)),
                      ),
                  ] else
                    Wrap(
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [
                        Text(
                          view.prices[slot] == null
                              ? tr('未登记价格')
                              : tr('输入 {i} · 输出 {o}', {
                                  'i': view.prices[slot]!['input'],
                                  'o': view.prices[slot]!['output'],
                                }),
                        ),
                        if (view.prices[slot] case final rates? when widget.readOnly)
                          Text(
                            tr('缓存读取 {read} · 缓存写入 {write}', {
                              'read': rates['cached_input'] ?? rates['input'],
                              'write': rates['cache_write'] ?? rates['input'],
                            }),
                          ),
                        if (!widget.readOnly)
                          TextButton(
                            key: ValueKey('edit-rate-$slot'),
                            onPressed: () => setState(() => _editing.add(slot)),
                            child: Text(tr('编辑')),
                          ),
                        if (!widget.readOnly && view.editable.contains(slot))
                          TextButton(
                            key: ValueKey('remove-rate-$slot'),
                            onPressed: () => setState(() => _reset.add(slot)),
                            child: Text(tr('移除本机价格')),
                          ),
                      ],
                    ),
                ],
              ],
            ),
          ),
        ),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: Text(widget.readOnly ? tr('关闭') : tr('取消'))),
        if (!widget.readOnly)
          FilledButton(
            key: const ValueKey('save-prices'),
            onPressed: slots.isEmpty ? null : _submit,
            child: Text(widget.switching ? tr('保存价格并切换') : tr('保存并重启内核')),
          ),
      ],
    );
  }
}
