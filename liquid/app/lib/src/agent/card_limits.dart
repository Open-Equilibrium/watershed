import '../rust/api/usage.dart';
import '../rust/third_party/meta_harness_core.dart';
import 'usage_limits.dart';
import 'usage_sources.dart';

class CardLimit {
  CardLimit({
    required this.label,
    required this.remaining,
    this.resetsAt,
    this.pace,
    this.accounts = 1,
    this.restores,
    this.account,
    this.from = const [],
  });

  CardLimit.ofWindow(UsageWindow window, int now, {this.account})
    : label = window.label,
      remaining = window.remainingPercent,
      resetsAt = resetOf(window),
      pace = paceOfWindow(window, now) ?? window.pace,
      accounts = 1,
      restores = null,
      from = const [];

  final String label;
  final int remaining;
  final int? resetsAt;
  final Pace? pace;
  final int accounts;
  final int? restores;
  final String? account;
  final List<String> from;
}

List<String> _from(Iterable<LimitAccount> accounts) => [
  ...{for (final account in accounts) ?account.sourceLabel},
  if (accounts.any((account) => account.hosts.isNotEmpty)) 'Signed-in accounts',
];

List<CardLimit> _pooled(PoolWindow window, int now) {
  if (window.kind == 'weekly' && window.columns.length > 1) {
    return [
      for (final PoolMember(:account, window: read) in window.members)
        CardLimit(
          label: read.label,
          remaining: remainingOf(read),
          resetsAt: resetOf(read),
          pace: paceOfWindow(read, now),
          account: account.name ?? account.email,
          from: _from([account]),
        ),
    ];
  }
  final several = window.members.length > 1;
  final next = window.resets
      .where((reset) => reset.at > now && (!several || reset.restores > 0))
      .firstOrNull;
  return [
    CardLimit(
      label: window.label,
      remaining: window.remainingPercent,
      resetsAt: next?.at,
      pace: window.pace,
      accounts: window.members.length,
      restores: several ? next?.restores : null,
      from: _from(window.members.map((member) => member.account)),
    ),
  ];
}

({List<CardLimit> rows, int? next}) cardLimits(
  UsageLimits? own,
  List<BridgeProviderLimits> sources, {
  required String? instance,
  required String? model,
  required int now,
}) {
  int? next;
  bool current(UsageWindow window) {
    final at = resetOf(window);
    if (at == null) return true;
    if (at <= now) return false;
    if (next == null || at < next!) next = at;
    return true;
  }

  final provider = sources
      .where(
        (entry) => entry.source == null && entry.account?.instance == instance,
      )
      .firstOrNull;
  final hubs = own?.notice == null
      ? const <String>{}
      : hubsOf(provider, sources);
  final rows = <CardLimit>[
    ...hubs.isEmpty
        ? const <CardLimit>[]
        : _hubPool(provider!, hubs, sources, model, now, current),
    if (own != null && own.notice == null)
      for (final window in own.windows.where(current)) .ofWindow(window, now),
    for (final entry in sources)
      if (entry.source case final source?
          when source.kind == .http &&
              source.instance != null &&
              source.instance == instance)
        for (final window in entry.limits.windows.where(current))
          .ofWindow(window, now, account: entry.provider),
  ];
  return (rows: rows, next: next);
}

List<CardLimit> _hubPool(
  BridgeProviderLimits provider,
  Set<String> hubs,
  List<BridgeProviderLimits> all,
  String? model,
  int now,
  bool Function(UsageWindow) current,
) {
  final driver = provider.account!.driver;
  final accounts = hubAccounts(all, hubs);
  final routed = accounts
      .where(hubRoutes(accounts, driver, model))
      .where((entry) => entry.limits.notice == null)
      .toList();
  bool signedIn(BridgeProviderLimits entry) {
    final account = entry.account;
    final email = account?.email?.toLowerCase();
    return entry.source == null &&
        email != null &&
        routed.any(
          (hub) =>
              hub.account!.driver == account!.driver &&
              hub.account!.workspaceId == account.workspaceId &&
              hub.account!.email?.toLowerCase() == email,
        );
  }

  final pools = collectLimitPools(
    collectLimitAccounts([
      (
        host: null,
        environment: null,
        label: '',
        limits: [...all.where(signedIn), ...routed],
      ),
    ], include: current),
    now,
  );
  return [
    for (final pool in pools)
      for (final window in displayWindows(pool)) ..._pooled(window, now),
  ];
}
