import '../rust/api/usage.dart';

enum PriceField {
  input('Input', false),
  output('Output', false),
  cacheRead('Cache read', true),
  cacheWrite('Cache write', true);

  const PriceField(this.label, this.optional);

  final String label;
  final bool optional;

  double? of(BridgeModelPrice price) => switch (this) {
    input => price.input,
    output => price.output,
    cacheRead => price.cacheRead,
    cacheWrite => price.cacheWrite,
  };
}

class PriceTarget {
  PriceTarget({
    required this.host,
    required this.label,
    required this.prices,
    required this.aliases,
    this.unavailable,
  });

  final String? host;
  final String label;
  final Map<String, BridgeModelPrice>? prices;
  final Map<String, String>? aliases;
  final String? unavailable;
}

class PriceDraft {
  const PriceDraft({
    required this.id,
    required this.model,
    required this.isNew,
    this.values = const {},
    this.alias,
    this.removed = false,
  });

  final String id;
  final String model;
  final bool isNew;
  final Map<PriceField, String> values;
  final String? alias;
  final bool removed;

  bool get blankValues => values.values.every((value) => value.trim().isEmpty);

  bool get empty =>
      isNew &&
      model.trim().isEmpty &&
      (alias ?? '').trim().isEmpty &&
      blankValues;

  bool get modelOnly => isNew && (alias ?? '').trim().isEmpty && blankValues;

  bool get untouched => !isNew && values.isEmpty && alias == null && !removed;

  PriceDraft copy({
    String? model,
    Map<PriceField, String>? values,
    String? Function()? alias,
    bool? removed,
  }) => PriceDraft(
    id: id,
    model: model ?? this.model,
    isNew: isNew,
    values: values ?? this.values,
    alias: alias == null ? this.alias : alias(),
    removed: removed ?? this.removed,
  );
}

typedef PriceCell = ({String value, String placeholder});

String formatRate(double rate) =>
    rate == rate.truncateToDouble() && rate.abs() < 1e15
    ? rate.toStringAsFixed(0)
    : '$rate';

final _rate = RegExp(
  r'^(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$',
  caseSensitive: false,
);

final _typed = RegExp(
  r'^\s*(?:\d*[.,]?\d*|(?:\d+[.,]?\d*|[.,]\d+)e[+-]?\d*)\s*$',
  caseSensitive: false,
);

bool isRateEdit(String previous, String next) {
  if (_typed.hasMatch(next)) return true;
  if (next.length >= previous.length) return false;
  var start = 0;
  while (start < next.length && next[start] == previous[start]) {
    start++;
  }
  return next.substring(start) ==
      previous.substring(previous.length - (next.length - start));
}

double? parseRate(String text) {
  final raw = text.trim().replaceFirst(',', '.');
  if (!_rate.hasMatch(raw)) return null;
  final value = double.tryParse(raw.startsWith('.') ? '0$raw' : raw);
  if (value == null || !value.isFinite || value < 0) return null;
  if (value == 0 && raw.split(RegExp('[eE]')).first.contains(RegExp('[1-9]'))) {
    return null;
  }
  return value;
}

PriceCell aliasCell(List<PriceTarget> targets, String model) {
  if (targets.any((target) => target.aliases == null)) {
    return (value: '', placeholder: 'Unavailable');
  }
  final values = {for (final target in targets) target.aliases![model] ?? ''};
  return values.length > 1
      ? (value: '', placeholder: 'Mixed')
      : (value: values.firstOrNull ?? '', placeholder: 'None');
}

String? _saved(PriceTarget target, String model, PriceField field) {
  final price = target.prices?[model];
  if (price == null) return null;
  final rate = field.of(price);
  return rate == null ? '' : formatRate(rate);
}

PriceCell priceCell(List<PriceTarget> targets, String model, PriceField field) {
  if (targets.any((target) => target.prices == null)) {
    return (value: '', placeholder: 'Unavailable');
  }
  final values = {for (final target in targets) _saved(target, model, field)};
  if (values.length > 1) return (value: '', placeholder: 'Mixed');
  final value = values.firstOrNull;
  return (
    value: value ?? '',
    placeholder: value == null
        ? 'Automatic'
        : field.optional
        ? 'Input rate'
        : '0.00',
  );
}

typedef PricePlan = ({
  BridgeUsagePriceChanges changes,
  Map<String, String> errors,
});

PricePlan priceChanges(PriceTarget target, List<PriceDraft> drafts) {
  final prices = <BridgeModelPrice>[];
  final removedPrices = <String>[];
  final aliases = <BridgeModelAlias>[];
  final removedAliases = <String>[];
  final errors = <String, String>{};
  for (final draft in drafts) {
    if (draft.empty) continue;
    final model = draft.model.trim();
    final current = target.aliases?[model];
    final had = target.prices?[model];
    if (draft.removed) {
      if (had != null) removedPrices.add(model);
      if (current != null) removedAliases.add(model);
      continue;
    }
    final alias = (draft.alias ?? current ?? '').trim();
    if (alias.isNotEmpty) {
      if (draft.alias == null && draft.values.isNotEmpty) {
        errors[draft.id] =
            '${target.label} maps this model. Remove it from "Apply to" or '
            'clear its mapping first.';
      } else if (model.isEmpty) {
        errors[draft.id] = 'Enter a model ID.';
      } else if (alias == model) {
        errors[draft.id] = 'Map to a different model.';
      } else {
        if (alias != current) {
          aliases.add(BridgeModelAlias(model: model, countedAs: alias));
        }
        if (had != null) removedPrices.add(model);
      }
      continue;
    }
    if (current != null) removedAliases.add(model);
    if ((current != null || !draft.isNew) && had == null && draft.blankValues) {
      continue;
    }
    String text(PriceField field) =>
        draft.values[field] ?? _saved(target, model, field) ?? '';
    final rates = <PriceField, double?>{};
    var valid = model.isNotEmpty;
    for (final field in PriceField.values) {
      final raw = text(field).trim();
      if (raw.isEmpty && field.optional) continue;
      final rate = parseRate(raw);
      if (rate == null) valid = false;
      rates[field] = rate;
    }
    if (!valid) {
      final missing = PriceField.values
          .where((field) => !field.optional && text(field).trim().isEmpty)
          .firstOrNull;
      errors[draft.id] = model.isEmpty
          ? 'Enter a model ID.'
          : missing != null
          ? '${missing.label} is required on ${target.label}.'
          : 'Use non-negative numbers for prices.';
      continue;
    }
    final next = BridgeModelPrice(
      model: model,
      input: rates[PriceField.input]!,
      output: rates[PriceField.output]!,
      cacheRead: rates[PriceField.cacheRead],
      cacheWrite: rates[PriceField.cacheWrite],
    );
    if (next != had) prices.add(next);
  }
  final mapped = {...?target.aliases}
    ..removeWhere((model, _) => removedAliases.contains(model))
    ..addAll({for (final alias in aliases) alias.model: alias.countedAs});
  for (final draft in drafts) {
    if (draft.removed || errors.containsKey(draft.id)) continue;
    var model = draft.model.trim();
    final seen = <String>{};
    while (mapped.containsKey(model)) {
      if (!seen.add(model)) {
        errors[draft.id] =
            'Model mappings cannot form a cycle on ${target.label}.';
        break;
      }
      model = mapped[model]!;
    }
  }
  return (
    changes: BridgeUsagePriceChanges(
      prices: prices,
      removedPrices: removedPrices,
      aliases: aliases,
      removedAliases: removedAliases,
    ),
    errors: errors,
  );
}

bool changesNothing(BridgeUsagePriceChanges changes) =>
    changes.prices.isEmpty &&
    changes.removedPrices.isEmpty &&
    changes.aliases.isEmpty &&
    changes.removedAliases.isEmpty;
