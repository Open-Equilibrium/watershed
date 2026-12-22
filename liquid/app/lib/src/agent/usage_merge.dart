import 'dart:math' as math;

import '../rust/api/usage.dart';

typedef HostSummary = ({
  String? host,
  String label,
  BridgeUsageSummary summary,
});

int bucketTokens(BridgeUsageBucket bucket) =>
    bucket.split.uncached +
    bucket.split.cached +
    bucket.split.cacheCreation +
    bucket.split.output;

class UsageTally {
  double cost = 0;
  int uncached = 0;
  int cached = 0;
  int cacheCreation = 0;
  int output = 0;
  int reasoning = 0;
  int records = 0;
  int unpricedRecords = 0;
  double unpricedTokens = 0;

  int get tokens => uncached + cached + cacheCreation + output;

  int get thinking => math.min(output, reasoning);

  bool get costUnknown => records > 0 && unpricedRecords >= records;

  double? get cacheHitRate {
    final input = uncached + cached + cacheCreation;
    return input == 0 ? null : cached / input;
  }

  double? get costPerMillion {
    final priced = tokens - unpricedTokens;
    return priced <= 0 || costUnknown ? null : cost / priced * 1e6;
  }

  void add(BridgeUsageBucket bucket) {
    cost += bucket.costUsd;
    uncached += bucket.split.uncached;
    cached += bucket.split.cached;
    cacheCreation += bucket.split.cacheCreation;
    output += bucket.split.output;
    reasoning += bucket.reasoning;
    records += bucket.records;
    unpricedRecords += bucket.unpricedRecords;
    final unpriced = bucket.unpricedTokens;
    if (unpriced != null) {
      unpricedTokens += unpriced;
    } else if (bucket.records > 0) {
      unpricedTokens +=
          bucketTokens(bucket) * bucket.unpricedRecords / bucket.records;
    }
  }
}

class ProviderUsage extends UsageTally {
  ProviderUsage(this.provider);

  final String provider;
  int sessions = 0;
}

class ModelUsage extends UsageTally {
  ModelUsage(this.provider, this.model);

  final String provider;
  final String model;

  String get key => '$provider:$model';
}

class PeriodUsage {
  PeriodUsage(this.day, this.hourStart);

  final String day;
  final String? hourStart;
  double cost = 0;
  int tokens = 0;
  final byProvider = <String, ({double cost, int tokens})>{};

  String get key => hourStart ?? day;

  void add(BridgeUsageBucket bucket) {
    final added = bucketTokens(bucket);
    cost += bucket.costUsd;
    tokens += added;
    final had = byProvider[bucket.provider] ?? (cost: 0.0, tokens: 0);
    byProvider[bucket.provider] = (
      cost: had.cost + bucket.costUsd,
      tokens: had.tokens + added,
    );
  }
}

typedef CostByType = ({
  double input,
  double cacheRead,
  double cacheWrite,
  double output,
  double unsplit,
});

typedef CostBySpeed = ({
  double standard,
  double fast,
  double ultrafast,
  double premium,
});

class MergedUsage extends UsageTally {
  int sessions = 0;
  double cacheSavings = 0;
  List<ProviderUsage> providers = const [];
  List<ModelUsage> models = const [];
  List<PeriodUsage> daily = const [];
  List<PeriodUsage> hourly = const [];
  CostByType categoryCost = (
    input: 0,
    cacheRead: 0,
    cacheWrite: 0,
    output: 0,
    unsplit: 0,
  );
  CostBySpeed speed = (standard: 0, fast: 0, ultrafast: 0, premium: 0);
  List<String> duplicateSources = const [];

  double get unpricedShare => records == 0 ? 0 : unpricedRecords / records;

  double costShare(UsageTally part) => cost == 0 ? 0 : part.cost / cost;

  double tokenShare(UsageTally part) => tokens == 0 ? 0 : part.tokens / tokens;
}

String _legacyKey(BridgeUsageSource source) =>
    '${source.hostId}\u0000${source.provider}\u0000${source.homePath}'
    '\u0000${source.volumeId}';

String Function(BridgeUsageSource) _sourceIdentity(
  Iterable<BridgeUsageSource> sources,
) {
  final parents = <String, String>{};
  String find(String key) {
    final next = parents[key];
    if (next == null || next == key) return key;
    return parents[key] = find(next);
  }

  for (final source in sources) {
    final physical = source.physicalSourceId;
    if (physical == null) continue;
    final legacy = find(_legacyKey(source));
    final shared = find('\u0001${source.provider}\u0000$physical');
    if (legacy != shared) parents[legacy] = shared;
  }
  return (source) => find(_legacyKey(source));
}

String _cell(BridgeUsageBucket bucket) =>
    '${bucket.day}\u0000${bucket.hourStart}\u0000${bucket.provider}'
    '\u0000${bucket.model}';

Iterable<BridgeUsageBucket> _bucketsOf(
  BridgeUsageSummary summary,
  BridgeUsageSource source,
) {
  final single =
      summary.sources
          .where((entry) => entry.provider == source.provider)
          .length ==
      1;
  return summary.buckets.where(
    (bucket) =>
        bucket.provider == source.provider &&
        (bucket.sourcePath == source.homePath ||
            (bucket.sourcePath == null && single)),
  );
}

BridgeUsageSummary _without(BridgeUsageSummary summary, Set<String> hidden) =>
    hidden.isEmpty
    ? summary
    : BridgeUsageSummary(
        readAtMs: summary.readAtMs,
        buckets: [
          for (final bucket in summary.buckets)
            if (!hidden.contains(bucket.provider)) bucket,
        ],
        sources: [
          for (final source in summary.sources)
            if (!hidden.contains(source.provider)) source,
        ],
        pricingSource: summary.pricingSource,
        pricedAtMs: summary.pricedAtMs,
        chatgptSharing: summary.chatgptSharing,
        accessRequests: summary.accessRequests,
      );

MergedUsage mergeUsage(
  List<HostSummary> hosts, {
  Set<String> hidden = const {},
  bool Function(BridgeUsageBucket bucket)? keep,
}) {
  final shown = [
    for (final host in hosts)
      (
        host: host.host,
        label: host.label,
        summary: _without(host.summary, hidden),
      ),
  ];
  final identity = _sourceIdentity(
    shown.expand((host) => host.summary.sources),
  );
  final ordered = [...shown]
    ..sort((a, b) {
      final newer = b.summary.readAtMs.compareTo(a.summary.readAtMs);
      return newer != 0 ? newer : (a.host ?? '').compareTo(b.host ?? '');
    });
  final owners = <String, (HostSummary, BridgeUsageSource)>{};
  final sessions = <String, int>{};
  final duplicates = <String>[];
  for (final status in const ['ok', 'partial', 'failed']) {
    for (final host in ordered) {
      for (final source in host.summary.sources) {
        if (source.status != status) continue;
        final key = identity(source);
        if (owners.containsKey(key)) {
          duplicates.add('${host.label}: ${source.shownPath}');
          continue;
        }
        owners[key] = (host, source);
        sessions[key] = source.distinctSessions;
      }
    }
  }
  final extra = <String?, Set<BridgeUsageBucket>>{};
  final seen = <String, Set<String>>{};
  for (final host in ordered) {
    for (final source in host.summary.sources) {
      if (source.status != 'partial') continue;
      final key = identity(source);
      final owner = owners[key];
      if (owner == null ||
          owner.$2.status != 'ok' ||
          host.summary.readAtMs <= owner.$1.summary.readAtMs) {
        continue;
      }
      final cells = seen[key] ??= {
        for (final bucket in _bucketsOf(owner.$1.summary, owner.$2))
          _cell(bucket),
      };
      final added = Set<BridgeUsageBucket>.identity();
      for (final bucket in _bucketsOf(host.summary, source)) {
        if (cells.add(_cell(bucket))) added.add(bucket);
      }
      if (added.isEmpty) continue;
      (extra[host.host] ??= Set.identity()).addAll(added);
      sessions[key] = math.max(sessions[key] ?? 0, source.distinctSessions);
    }
  }

  final merged = MergedUsage()..duplicateSources = duplicates;
  final providers = <String, ProviderUsage>{};
  final models = <String, ModelUsage>{};
  final daily = <String, PeriodUsage>{};
  final hourly = <String, PeriodUsage>{};
  var input = 0.0, cacheRead = 0.0, cacheWrite = 0.0, outputCost = 0.0;
  var fast = 0.0, ultrafast = 0.0, premium = 0.0;
  for (final host in shown) {
    final ownedProviders = <String>{};
    final ownedPaths = <String>{};
    for (final source in host.summary.sources) {
      if (source.status == 'missing') continue;
      final key = identity(source);
      final owner = owners[key];
      if (owner == null ||
          owner.$1.host != host.host ||
          !identical(owner.$2, source)) {
        continue;
      }
      ownedProviders.add(source.provider);
      ownedPaths.add('${source.provider}\u0000${source.homePath}');
      final counted = sessions[key] ?? source.distinctSessions;
      merged.sessions += counted;
      if (counted == 0) continue;
      (providers[source.provider] ??= ProviderUsage(
        source.provider,
      )).sessions += counted;
    }
    final supplemental = extra[host.host] ?? const {};
    for (final bucket in host.summary.buckets) {
      final path = bucket.sourcePath;
      final owned =
          supplemental.contains(bucket) ||
          (path == null
              ? ownedProviders.contains(bucket.provider)
              : ownedPaths.contains('${bucket.provider}\u0000$path'));
      if (!owned || !(keep?.call(bucket) ?? true)) continue;
      merged.add(bucket);
      merged.cacheSavings += bucket.cacheSavingsUsd;
      final parts = bucket.categoryCost;
      if (parts != null) {
        input += parts.input;
        cacheRead += parts.cacheRead;
        cacheWrite += parts.cacheWrite;
        outputCost += parts.output;
      }
      fast += bucket.fastCostUsd;
      ultrafast += bucket.ultrafastCostUsd;
      premium += bucket.speedPremiumUsd;
      (providers[bucket.provider] ??= ProviderUsage(
        bucket.provider,
      )).add(bucket);
      (models['${bucket.provider}\u0000${bucket.model}'] ??= ModelUsage(
        bucket.provider,
        bucket.model,
      )).add(bucket);
      (daily[bucket.day] ??= PeriodUsage(bucket.day, null)).add(bucket);
      if (bucket.hourStart case final hour?) {
        (hourly[hour] ??= PeriodUsage(bucket.day, hour)).add(bucket);
      }
    }
  }
  int byCost(UsageTally a, UsageTally b) {
    final dearer = b.cost.compareTo(a.cost);
    return dearer != 0 ? dearer : b.tokens.compareTo(a.tokens);
  }

  return merged
    ..providers = (providers.values.toList()..sort(byCost))
    ..models = (models.values.toList()..sort(byCost))
    ..daily = (daily.values.toList()..sort((a, b) => a.key.compareTo(b.key)))
    ..hourly = (hourly.values.toList()..sort((a, b) => a.key.compareTo(b.key)))
    ..categoryCost = (
      input: input,
      cacheRead: cacheRead,
      cacheWrite: cacheWrite,
      output: outputCost,
      unsplit: math.max(
        0,
        merged.cost - input - cacheRead - cacheWrite - outputCost,
      ),
    )
    ..speed = (
      standard: math.max(0, merged.cost - fast - ultrafast),
      fast: fast,
      ultrafast: ultrafast,
      premium: premium,
    );
}

String _malformed(int count) =>
    '$count malformed or inconsistent usage record(s) were skipped; usage may '
    'be incomplete.';

List<String> usageSourceMessages(List<BridgeUsageSource> sources) {
  final identity = _sourceIdentity(sources);
  final messages = <String>{};
  final malformed = <String, int>{};
  for (final source in sources) {
    if (source.status != 'partial' &&
        source.status != 'failed' &&
        source.provider != 'cursor' &&
        !(source.status == 'missing' && source.malformedRecords > 0)) {
      continue;
    }
    var message = source.message;
    if (source.malformedRecords > 0) {
      final key = identity(source);
      malformed[key] = math.max(malformed[key] ?? 0, source.malformedRecords);
      final warning = _malformed(source.malformedRecords);
      if (message != null && message.endsWith(warning)) {
        message = message.substring(0, message.length - warning.length).trim();
      }
    }
    if (message != null && message.isNotEmpty) messages.add(message);
  }
  final total = malformed.values.fold(0, (sum, count) => sum + count);
  if (total > 0) messages.add(_malformed(total));
  return [...messages];
}
