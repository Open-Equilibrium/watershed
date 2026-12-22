import 'usage_providers.dart';

enum UsageMetric { cost, tokens, limits }

const usageWindows = [1, 7, 30, 90];

typedef UsagePagePreferences = ({
  UsageMetric metric,
  int days,
  Set<String> hidden,
});

class UsagePreferences {
  Future<void> Function(Map<String, Object?> json)? saveTo;

  static const UsagePagePreferences _initial = (
    metric: UsageMetric.limits,
    days: 30,
    hidden: {},
  );

  UsagePagePreferences _value = _initial;

  UsagePagePreferences get value => _value;

  void restore(Map<String, Object?>? json) {
    final days = json?['days'];
    final hidden = json?['hidden'];
    _value = (
      metric:
          UsageMetric.values.asNameMap()[json?['metric']] ?? _initial.metric,
      days: days is int && usageWindows.contains(days) ? days : _initial.days,
      hidden: {
        if (hidden is List)
          for (final provider in hidden)
            if (usageProviders.containsKey(provider)) provider as String,
      },
    );
  }

  Future<void> change({
    UsageMetric? metric,
    int? days,
    Set<String>? hidden,
  }) async {
    _value = (
      metric: metric ?? _value.metric,
      days: days ?? _value.days,
      hidden: hidden ?? _value.hidden,
    );
    await saveTo?.call({
      'metric': _value.metric.name,
      'days': _value.days,
      'hidden': [..._value.hidden],
    });
  }
}

final usagePreferences = UsagePreferences();
