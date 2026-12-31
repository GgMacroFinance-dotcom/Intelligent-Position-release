// Partner 本机价格（美元 / 百万 token）。模型名保留端点前缀，包括名称里的斜杠。
typedef Rates = Map<String, double>;
typedef PriceChanges = Map<String, Rates?>;

class Pricing {
  const Pricing({
    this.selected,
    this.prices = const {},
    this.editable = const {},
    this.missing = const {},
    this.budgets = const {},
  });

  factory Pricing.fromJson(Map<String, dynamic> j) => Pricing(
    selected: j['selected'] as String?,
    prices: {
      for (final e in (j['prices'] as Map).entries)
        e.key as String: e.value == null
            ? null
            : {
                for (final p in (e.value as Map).entries)
                  if (p.value != null) p.key as String: (p.value as num).toDouble(),
              },
    },
    editable: (j['editable'] as List).cast<String>().toSet(),
    budgets: {for (final e in (j['budgets'] as Map).entries) e.key as String: (e.value as num).toDouble()},
    missing: {for (final e in (j['missing'] as Map).entries) e.key as String: (e.value as List).cast<String>()},
  );

  final String? selected;
  final Map<String, Rates?> prices;
  final Set<String> editable;
  final Map<String, List<String>> missing;
  final Map<String, double> budgets;
}

class PricingProblem implements Exception {
  const PricingProblem(this.message);
  final String message;
  @override
  String toString() => message;
}
