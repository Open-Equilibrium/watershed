import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/usage.dart';
import '../session/session_state.dart';
import 'usage_access.dart';
import 'usage_credits.dart';
import 'usage_limits.dart';
import 'usage_merge.dart';

enum UsageScan { unavailable, scanning, refreshing, updating, ready }

class UsageData extends ChangeNotifier {
  UsageData(this.state);

  final SessionState state;

  final _periods = <int, BridgeUsagePeriod>{};
  final _summaries = <(String?, int), BridgeUsageSummary>{};
  final _errors = <(String?, int), String>{};
  final _loading = <(String?, int)>{};
  final _asked = <(String?, int), int>{};
  final _access =
      <String?, (String? environment, List<BridgeUsageAccessRequest>)>{};

  final _accessProblems = <String?, String>{};

  final _limits =
      <String?, (String? environment, List<BridgeProviderLimits>)>{};
  final _limitErrors = <String?, String>{};
  final _limitTurns = <String?, int>{};
  var _limitsLoading = 0;
  int limitsReadAt = 0;

  var _disposed = false;

  List<String?> get hosts => state.hostAddresses;

  String label(String? address) => state.hostNameOf(address);

  BridgeUsagePeriod? period(int days) => _periods[days];

  BridgeUsageSummary? summary(String? address, int days) =>
      _summaries[(address, days)];

  String? error(String? address, int days) => state.hostOf(address) == null
      ? state.hostProblems.value[address] ?? 'Unavailable'
      : _errors[(address, days)];

  bool loading(String? address, int days) => _loading.contains((address, days));

  List<HostSummary> summaries(Iterable<String?> selected, int days) => [
    for (final address in selected)
      if (_summaries[(address, days)] case final summary?)
        (host: address, label: label(address), summary: summary),
  ];

  bool answered(Iterable<String?> selected, int days) =>
      _periods.containsKey(days) &&
      selected.every(
        (address) =>
            _summaries.containsKey((address, days)) ||
            error(address, days) != null,
      );

  List<UsageAccessPrompt> accessPrompts(Iterable<String?> selected) => [
    for (final address in selected)
      if (_access[address] case (final environment, final requests)
          when state.hostOf(address) != null &&
              state.environmentOf(address) == environment)
        for (final request in requests)
          usageAccessPrompt(state, address, request),
  ];

  List<String> accessProblems(Iterable<String?> selected) => [
    for (final address in selected)
      if (_accessProblems[address] case final problem?
          when state.hostOf(address) != null)
        'Could not check which agents may show usage on ${label(address)}. '
            '$problem',
  ];

  void accessAnswered(Iterable<UsageAccessChange> saved) {
    for (final prompt in saved) {
      if (_access[prompt.host] case (final environment, final requests)
          when environment == prompt.environment) {
        _access[prompt.host] = (
          environment,
          [
            for (final request in requests)
              if (request.instance != prompt.instance) request,
          ],
        );
      }
      for (final key in _asked.keys.where((key) => key.$1 == prompt.host)) {
        _asked[key] = _asked[key]! + 1;
        _loading.remove(key);
      }
    }
    _changed();
  }

  UsageScan scan(String? address, int days) {
    final summary = _summaries[(address, days)];
    final refreshing =
        summary?.sources.any((source) => source.refreshing) ?? false;
    if (error(address, days) != null) return UsageScan.unavailable;
    if (summary == null) return UsageScan.scanning;
    if (refreshing) return UsageScan.updating;
    return loading(address, days) ? UsageScan.refreshing : UsageScan.ready;
  }

  void _changed() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  Future<void> load(
    int days, {
    bool refresh = false,
    bool missing = false,
  }) async {
    final first = [for (final address in hosts) ?state.hostOf(address)]
        .firstOrNull;
    if (first == null) {
      _changed();
      return;
    }
    if (refresh || !_periods.containsKey(days)) {
      try {
        _periods[days] = first.usagePeriod(days);
      } on Object catch (error) {
        for (final address in hosts) {
          _errors[(address, days)] = '$error';
        }
        _changed();
        return;
      }
    }
    await Future.wait([
      for (final address in hosts)
        if (!missing ||
            !_summaries.containsKey((address, days)) && !loading(address, days))
          _loadHost(address, days, refresh),
    ]);
  }

  Future<void> _loadHost(String? address, int days, bool refresh) async {
    final host = state.hostOf(address);
    final period = _periods[days];
    if (host == null || period == null) return;
    final environment = state.environmentOf(address);
    final key = (address, days);
    final turn = (_asked[key] ?? 0) + 1;
    _asked[key] = turn;
    _loading.add(key);
    _errors.remove(key);
    _changed();
    bool stale() => _disposed || _asked[key] != turn;
    void keep(BridgeUsageSummary summary) {
      _summaries[key] = summary;
      if (summary.accessProblem case final problem?) {
        _accessProblems[address] = problem;
        if (_access[address]?.$1 == environment) return;
      } else {
        _accessProblems.remove(address);
      }
      _access[address] = (environment, summary.accessRequests);
    }

    try {
      var how = refresh
          ? BridgeUsageRead.refresh
          : _summaries.containsKey(key)
          ? BridgeUsageRead.complete
          : BridgeUsageRead.provisional;
      var summary = await host.usage(period, how);
      if (stale()) return;
      keep(summary);
      _changed();
      if (how == BridgeUsageRead.provisional &&
          summary.sources.any((source) => source.refreshing)) {
        how = BridgeUsageRead.complete;
        summary = await host.usage(period, how);
        if (stale()) return;
        keep(summary);
      }
    } on Object catch (error) {
      if (stale()) return;
      _errors[key] = '$error';
    }
    _loading.remove(key);
    _changed();
  }

  List<HostLimits> limits(Iterable<String?> selected) => [
    for (final address in selected)
      if (_limits[address] case (final environment, final limits))
        (
          host: address,
          environment: environment,
          label: label(address),
          limits: limits,
        ),
  ];

  bool limitsAnswered(Iterable<String?> selected) => selected.every(
    (address) => _limits.containsKey(address) || limitError(address) != null,
  );

  bool get loadingLimits => _limitsLoading > 0;

  String? limitError(String? address) => state.hostOf(address) == null
      ? state.hostProblems.value[address] ?? 'Unavailable'
      : _limitErrors[address];

  Future<void> loadLimits(
    Iterable<String?> selected, {
    required bool fresh,
  }) async {
    _limitsLoading++;
    _changed();
    await Future.wait([
      for (final address in selected) _loadLimits(address, fresh),
    ]);
    _limitsLoading--;
    limitsReadAt = DateTime.now().millisecondsSinceEpoch;
    _changed();
  }

  int _nextTurn(String? address) =>
      _limitTurns[address] = (_limitTurns[address] ?? 0) + 1;

  void take(CreditRead read) {
    final (:host, :environment, instance: _, source: _) = read.redeem;
    if (state.environmentOf(host) != environment) return;
    _nextTurn(host);
    if (read.limits case final limits?) {
      _limits[host] = (environment, limits);
      _limitErrors.remove(host);
      limitsReadAt = DateTime.now().millisecondsSinceEpoch;
    } else {
      _limitErrors[host] = '${read.problem}';
    }
    _changed();
  }

  Future<void> _loadLimits(String? address, bool fresh) async {
    final host = state.hostOf(address);
    if (host == null) return;
    final environment = state.environmentOf(address);
    final turn = _nextTurn(address);
    final credits = CreditUses.of(state);
    final started = credits.mark();
    try {
      final limits = await host.usageLimits(fresh: fresh);
      if (_limitTurns[address] != turn) return;
      _limits[address] = (environment, limits);
      _limitErrors.remove(address);
      credits.readSucceeded(address, environment, started);
    } on Object catch (error) {
      if (_limitTurns[address] != turn) return;
      _limitErrors[address] = '$error';
    }
    _changed();
  }
}
