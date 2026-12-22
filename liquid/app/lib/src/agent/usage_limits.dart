import 'dart:math' as math;

import '../rust/api/details.dart';
import '../rust/api/usage.dart';
import 'usage_providers.dart';
import 'usage_sources.dart';

typedef HostLimits = ({
  String? host,
  String? environment,
  String label,
  List<BridgeProviderLimits> limits,
});

typedef Redeem = ({
  String? host,
  String? environment,
  String instance,
  String? source,
});

enum UsagePace { ahead, on, under }

class LimitAccount {
  LimitAccount({
    required this.key,
    required this.driver,
    required this.name,
    required this.email,
    required this.plan,
    required this.accentColor,
    required this.hosts,
    required this.sourceLabel,
    required this.redeem,
    required this.hubCredit,
    required this.redeems,
    required this.identity,
    required this.workspace,
    required this.windows,
    required this.checkedAt,
    required this.credits,
    required this.zeroSpendCap,
    required this.usageUrl,
  });

  final String key;
  final String driver;
  final String? name;
  final String? email;
  final String? plan;
  final String? accentColor;
  final List<String> hosts;
  final String? sourceLabel;
  final Redeem redeem;
  final String? hubCredit;
  final Set<Redeem> redeems;
  final String identity;
  final String? workspace;
  final List<BridgeUsageWindow> windows;
  final int checkedAt;
  final BridgeResetCredits? credits;
  final bool zeroSpendCap;
  final String? usageUrl;

  String get title => name ?? driverName(driver);

  LimitAccount redeemedBy(
    LimitAccount by, {
    required BridgeResetCredits? credits,
    required String? plan,
  }) => LimitAccount(
    key: key,
    driver: driver,
    name: name,
    email: email,
    plan: plan,
    accentColor: accentColor,
    hosts: hosts,
    sourceLabel: sourceLabel,
    redeem: by.redeem,
    hubCredit: by.hubCredit,
    redeems: redeems,
    identity: identity,
    workspace: workspace,
    windows: windows,
    checkedAt: checkedAt,
    credits: credits,
    zeroSpendCap: zeroSpendCap,
    usageUrl: usageUrl,
  );

  List<ResetChoice> choices(int now, {bool compact = false}) =>
      switch (credits) {
        final credits? when redeem.source == null || hubCredit != null =>
          resetCreditChoices(
            credits,
            now,
            compact: compact,
            single: redeem.source != null,
          ),
        _ => const [],
      };

  bool sharesSubscription(LimitAccount other) =>
      redeems.any(other.redeems.contains) ||
      (identity.isNotEmpty &&
          identity == other.identity &&
          (workspace == null ||
              other.workspace == null ||
              workspace == other.workspace));
}

String _identity(BridgeLimitsAccount account) {
  final email = account.email?.trim().toLowerCase();
  if (email != null && email.isNotEmpty) return '${account.driver}:$email';
  final print = account.credentialFingerprint;
  return print == null ? '' : '${account.driver}:credential:$print';
}

class LimitKeys {
  LimitKeys(List<HostLimits> hosts) {
    for (final host in hosts) {
      for (final entry in host.limits) {
        final account = entry.account;
        if (account == null) continue;
        final identity = _identity(account);
        if (account.workspaceId case final workspace?
            when identity.isNotEmpty) {
          (_workspaces[identity] ??= {}).add(workspace);
        }
      }
    }
  }

  final _workspaces = <String, Set<String>>{};

  String? login(BridgeProviderLimits entry) {
    final account = entry.account;
    final identity = account == null ? '' : _identity(account);
    if (identity.isEmpty) return null;
    if (account!.workspaceId case final workspace?) {
      return '$identity:$workspace';
    }
    final known = _workspaces[identity];
    if (known == null) return identity;
    return known.length == 1 ? '$identity:${known.single}' : null;
  }

  String row(HostLimits host, BridgeProviderLimits entry) =>
      login(entry) ?? _ownKey(host, entry);
}

String _ownKey(HostLimits host, BridgeProviderLimits entry) {
  final instance = entry.account?.instance ?? entry.provider;
  return switch (entry.source) {
    null => '${host.host}:$instance',
    final source =>
      '${sourceIdentity(host.host, source)}:$instance:'
          '${entry.account?.workspaceId ?? ''}',
  };
}

LimitAccount _accountOf(
  HostLimits host,
  BridgeProviderLimits entry, {
  required bool several,
}) {
  final account = entry.account;
  final source = entry.source;
  final redeem = (
    host: host.host,
    environment: host.environment,
    instance: account?.instance ?? entry.provider,
    source: source?.id,
  );
  return LimitAccount(
    key: _ownKey(host, entry),
    driver: account?.driver ?? entry.provider,
    name: account == null || source != null && account.email == null
        ? entry.provider
        : account.name,
    email: account?.email,
    plan: account?.plan,
    accentColor: account?.accentColor,
    hosts: [if (source == null) host.label],
    sourceLabel: source == null
        ? null
        : several
        ? '${host.label} · ${source.label}'
        : source.label,
    redeem: redeem,
    hubCredit: source == null ? null : account?.resetCredits?.nextCreditId,
    redeems: {redeem},
    identity: account == null ? '' : _identity(account),
    workspace: account?.workspaceId,
    windows: entry.limits.windows,
    checkedAt: account?.checkedAtMs ?? 0,
    credits: account?.resetCredits,
    zeroSpendCap: account?.zeroSpendCap ?? false,
    usageUrl: account?.external_?.url,
  );
}

LimitAccount _merged(LimitAccount had, LimitAccount next) {
  final winner = next.checkedAt > had.checkedAt ? next : had;
  final hosts = {...had.hosts, ...next.hosts}.toList();
  final namedByHub = [
    had,
    next,
  ].any((account) => account.hosts.isEmpty && account.email != null);
  final name = had.name ?? next.name;
  return LimitAccount(
    key: had.key,
    driver: had.driver,
    name:
        namedByHub &&
            name?.toLowerCase() == driverName(had.driver).toLowerCase()
        ? null
        : name,
    email: had.email ?? next.email,
    plan: had.plan ?? next.plan,
    accentColor: had.accentColor ?? next.accentColor,
    hosts: hosts,
    sourceLabel: hosts.isEmpty ? had.sourceLabel ?? next.sourceLabel : null,
    redeem: winner.redeem,
    hubCredit: winner.hubCredit,
    redeems: {...had.redeems, ...next.redeems},
    identity: had.identity,
    workspace: had.workspace ?? next.workspace,
    windows: winner.windows,
    checkedAt: winner.checkedAt,
    credits: winner.credits,
    zeroSpendCap: winner.zeroSpendCap,
    usageUrl: winner.usageUrl,
  );
}

List<LimitAccount> collectLimitAccounts(
  List<HostLimits> hosts, {
  List<HostLimits>? known,
}) {
  final keys = LimitKeys(known ?? hosts);
  final accounts = <String, LimitAccount>{};
  final credited = <String, LimitAccount>{};
  final planned = <String, LimitAccount>{};
  final byHub = <String, LimitAccount>{};
  for (final hub in [false, true]) {
    for (final host in hosts) {
      for (final entry in host.limits) {
        if (entry.limits.notice != null) continue;
        if (hub ? !ofHub(entry) : entry.source != null) continue;
        final next = _accountOf(host, entry, several: hosts.length > 1);
        final key = keys.row(host, entry);
        void freshest(Map<String, LimitAccount> of) {
          final had = of[key];
          if (had == null || next.checkedAt > had.checkedAt) of[key] = next;
        }

        if (next.credits != null) freshest(credited);
        if (next.plan != null) freshest(planned);
        if (next.hubCredit != null) freshest(byHub);
        final had = accounts[key];
        accounts[key] = had == null ? next : _merged(had, next);
      }
    }
  }
  return [
    for (final MapEntry(:key, value: account) in accounts.entries)
      account.redeemedBy(
        byHub[key] ?? credited[key] ?? account,
        credits: credited[key]?.credits,
        plan: planned[key]?.plan ?? account.plan,
      ),
  ];
}

int? resetOf(BridgeUsageWindow window) =>
    window.windowEndMs ?? window.resetsAtMs;

double? _elapsed(BridgeUsageWindow window, int now) {
  final at = resetOf(window);
  final minutes = window.durationMins;
  if (at == null || minutes == null || minutes <= 0) return null;
  final length = minutes * 60000;
  return ((length - (at - now)) / length).clamp(0.0, 1.0);
}

UsagePace _pace(double used, double elapsed) {
  final gap = used - elapsed * 100;
  if (gap > 5) return UsagePace.ahead;
  if (gap < -5) return UsagePace.under;
  return UsagePace.on;
}

int? timeLeftPercent(BridgeUsageWindow window, int now) =>
    switch (_elapsed(window, now)) {
      final elapsed? => ((1 - elapsed) * 100).round(),
      null => null,
    };

double _used(BridgeUsageWindow window) =>
    window.usedPercent.clamp(0, 100).toDouble();

int remainingOf(BridgeUsageWindow window) => (100 - _used(window)).round();

UsagePace? paceOfWindow(BridgeUsageWindow window, int now) =>
    switch (_elapsed(window, now)) {
      final elapsed? => _pace(_used(window), elapsed),
      null => null,
    };

class PoolMember {
  PoolMember(this.account, this.window, this.refill);

  final LimitAccount account;
  final BridgeUsageWindow window;
  final double refill;
}

typedef PoolReset = ({PoolMember member, int at, int restores});

class PoolWindow {
  PoolWindow({
    required this.id,
    required this.kind,
    required this.label,
    required this.members,
    required this.columns,
    required this.usedPercent,
    required this.remainingPercent,
    required this.pace,
    required this.resets,
  });

  final String id;
  final String kind;
  final String label;
  final List<PoolMember> members;
  final List<(LimitAccount, PoolMember?)> columns;
  final int usedPercent;
  final int remainingPercent;
  final UsagePace? pace;
  final List<PoolReset> resets;
}

class LimitPool {
  LimitPool(this.driver, this.accounts, this.windows);

  final String driver;
  final List<LimitAccount> accounts;
  final List<PoolWindow> windows;
}

const _kinds = {'session': 0, 'weekly': 1, 'monthly': 2, 'other': 3};

typedef LimitsReport = ({
  List<LimitAccount> accounts,
  List<BridgeProviderLimits> unread,
});

bool reportsDriver(BridgeProviderLimits entry, String driver) =>
    (entry.account?.driver ?? entry.provider) == driver;

LimitsReport limitsReport(
  HostLimits host,
  String driver, {
  String? instance,
  String? model,
}) {
  final keys = LimitKeys([host]);
  final hubs = hubsOf(
    host.limits
        .where(
          (entry) =>
              entry.source == null && entry.account?.instance == instance,
        )
        .firstOrNull,
    host.limits,
  );
  final reached = hubAccounts(host.limits, hubs.isEmpty ? null : hubs);
  final routed = reached
      .where(
        hubs.isEmpty
            ? (entry) => reportsDriver(entry, driver)
            : hubRoutes(reached, driver, model),
      )
      .toList();
  final drivers = routed.isEmpty
      ? {driver}
      : {for (final entry in routed) entry.account!.driver};
  final logins = {for (final entry in routed) ?keys.login(entry)};
  final entries = [
    for (final entry in host.limits)
      if (entry.source == null &&
          drivers.any((driver) => reportsDriver(entry, driver)) &&
          (hubs.isEmpty || logins.contains(keys.login(entry))))
        entry,
    ...routed,
  ];
  final accounts = collectLimitAccounts(
    [
      (
        host: host.host,
        environment: host.environment,
        label: host.label,
        limits: entries,
      ),
    ],
    known: [host],
  );
  final shown = {
    for (final entry in entries)
      if (entry.limits.notice == null) keys.row(host, entry),
  };
  return (
    accounts: accounts,
    unread: [
      for (final entry in entries)
        if (entry.limits.notice != null && shown.add(keys.row(host, entry)))
          entry,
      for (final entry in host.limits)
        if (_failedHub(entry) &&
            (hubs.isEmpty || hubs.contains(entry.source!.id)))
          entry,
    ],
  );
}

bool _failedHub(BridgeProviderLimits entry) =>
    ofHub(entry) && entry.source!.failed;

bool reportsLimits(BridgeProviderLimits entry, String driver) =>
    reportsDriver(entry, driver) || _failedHub(entry);

int _kindRank(String kind) => _kinds[kind] ?? 3;

(int, String) _antigravityGroup(String id, String text) {
  final label = text.trim().toLowerCase();
  final labelGroup = RegExp(r'^(.+?)(?: · .+| session| weekly)$')
      .firstMatch(label)
      ?.group(1)
      ?.trim();
  final prefix = RegExp(r'^(.+)-[^-]+$')
      .firstMatch(id)
      ?.group(1)
      ?.toLowerCase();
  if (prefix == 'gemini' ||
      (prefix?.startsWith('gemini-') ?? false) ||
      label == 'session' ||
      label == 'weekly' ||
      label.startsWith('gemini ') ||
      (labelGroup?.startsWith('gemini') ?? false)) {
    return (0, prefix ?? 'gemini');
  }
  if (prefix == '3p' ||
      (prefix?.startsWith('3p-') ?? false) ||
      label.startsWith('claude and gpt ') ||
      (labelGroup?.contains('claude') ?? false) ||
      (labelGroup?.contains('gpt') ?? false)) {
    return (1, prefix ?? '3p');
  }
  return (
    2,
    prefix ??
        (labelGroup != 'antigravity' ? labelGroup : null) ??
        id.toLowerCase(),
  );
}

int _compareWindows(
  String driver,
  (String, String, String) left,
  (String, String, String) right,
) {
  if (driver != 'antigravity') {
    return _kindRank(left.$2) - _kindRank(right.$2);
  }
  final a = _antigravityGroup(left.$1, left.$3);
  final b = _antigravityGroup(right.$1, right.$3);
  for (final order in [
    a.$1 - b.$1,
    a.$2.compareTo(b.$2),
    _kindRank(left.$2) - _kindRank(right.$2),
  ]) {
    if (order != 0) return order;
  }
  return left.$1.compareTo(right.$1);
}

const _codexCapacity = {
  'ChatGPT Plus Subscription': 1,
  'ChatGPT Pro 100 Subscription': 5,
  'ChatGPT Pro 200 Subscription': 20,
};

const _claudeCapacity = {'Pro': 1, 'Max': 5, 'Ultra': 20};

int? _capacity(LimitAccount account, String kind) {
  if (account.driver == 'codex' && (kind == 'session' || kind == 'weekly')) {
    return _codexCapacity[account.plan];
  }
  if (account.driver == 'claudeAgent' && kind == 'session') {
    return _claudeCapacity[account.plan];
  }
  return null;
}

String _poolKey(String driver, BridgeUsageWindow window) =>
    driver == 'codex' && window.id != 'individual'
    ? window.kind
    : '${window.kind}:${window.id}';

PoolMember _member(LimitAccount account, BridgeUsageWindow reported, int now) {
  final spent = reported.kind != 'session'
      ? null
      : account.windows
            .where(
              (window) =>
                  _used(window) >= 100 &&
                  switch (account.driver) {
                    'claudeAgent' => window.id == 'seven_day',
                    'codex' => window.kind == 'weekly',
                    _ => false,
                  },
            )
            .firstOrNull;
  if (spent == null) return PoolMember(account, reported, _used(reported));
  final weekly = resetOf(spent);
  final session = resetOf(reported);
  final cutoff = math.max(now, account.checkedAt);
  int? resetsAt;
  var refill = 0.0;
  if (weekly != null &&
      session != null &&
      weekly > cutoff &&
      session > cutoff) {
    if (session <= weekly) {
      (resetsAt, refill) = (weekly, 100);
    } else if (_used(reported) >= 100) {
      (resetsAt, refill) = (session, 100);
    } else {
      (resetsAt, refill) = (weekly, 100 - _used(reported));
    }
  }
  return PoolMember(
    account,
    BridgeUsageWindow(
      id: reported.id,
      kind: reported.kind,
      usedPercent: 100,
      windowEndMs: resetsAt,
      label: reported.label,
      remainingPercent: 0,
    ),
    refill,
  );
}

List<PoolWindow> _poolWindows(List<LimitAccount> accounts, int now) {
  final byKey = <String, List<PoolMember>>{};
  for (final account in accounts) {
    for (final reported in account.windows) {
      final member = _member(account, reported, now);
      final pooled = _poolKey(account.driver, member.window);
      final taken =
          byKey[pooled]?.any((other) => other.account == account) ?? false;
      final key = taken ? '${member.window.kind}:${member.window.id}' : pooled;
      (byKey[key] ??= []).add(member);
    }
  }
  final pools = [
    for (final MapEntry(:key, value: members) in byKey.entries)
      _poolWindow(key, members, accounts, now),
  ];
  final driver = accounts.firstOrNull?.driver ?? '';
  return pools..sort(
    (a, b) => _compareWindows(
      driver,
      (a.id, a.kind, a.label),
      (b.id, b.kind, b.label),
    ),
  );
}

PoolWindow _poolWindow(
  String key,
  List<PoolMember> members,
  List<LimitAccount> accounts,
  int now,
) {
  final first = members.first.window;
  final capacities = [
    for (final member in members) _capacity(member.account, first.kind),
  ];
  final weights = {
    for (final (index, member) in members.indexed)
      member: capacities.contains(null) ? 1 : capacities[index]!,
  };
  final total = weights.values.fold(0, (sum, weight) => sum + weight);
  final used =
      (members.fold(
                0.0,
                (sum, member) => sum + _used(member.window) * weights[member]!,
              ) /
              total)
          .clamp(0.0, 100.0);
  var timedWeight = 0;
  var timedUsed = 0.0;
  var timedElapsed = 0.0;
  for (final member in members) {
    final elapsed = _elapsed(member.window, now);
    if (elapsed == null) continue;
    final weight = weights[member]!;
    timedWeight += weight;
    timedUsed += _used(member.window) * weight;
    timedElapsed += elapsed * weight;
  }
  final resets = <PoolReset>[
    for (final member in members)
      if (resetOf(member.window) case final at?)
        (
          member: member,
          at: at,
          restores: (member.refill * weights[member]! / total).round(),
        ),
  ]..sort((a, b) => a.at.compareTo(b.at));
  return PoolWindow(
    id: members.first.account.driver == 'codex' ? key : first.id,
    kind: first.kind,
    label: first.label,
    members: members,
    columns: [
      for (final account in accounts)
        (
          account,
          members.where((member) => member.account == account).firstOrNull,
        ),
    ],
    usedPercent: used.round(),
    remainingPercent: (100 - used).round(),
    pace: timedWeight == 0
        ? null
        : _pace(timedUsed / timedWeight, timedElapsed / timedWeight),
    resets: resets,
  );
}

List<LimitPool> collectLimitPools(List<LimitAccount> accounts, int now) {
  final byDriver = <String, List<LimitAccount>>{};
  for (final account in accounts) {
    (byDriver[account.driver] ??= []).add(account);
  }
  return [
    for (final MapEntry(key: driver, value: members) in byDriver.entries)
      _pool(driver, members, now),
  ];
}

LimitPool _pool(String driver, List<LimitAccount> members, int now) {
  final windows = [for (final account in members) ...account.windows]
    ..sort(
      (a, b) => _compareWindows(
        driver,
        (a.id, a.kind, a.label),
        (b.id, b.kind, b.label),
      ),
    );
  final leading = windows.firstOrNull;
  int nextReset(LimitAccount account) {
    final window = account.windows
        .where(
          (window) =>
              leading != null &&
              _poolKey(driver, window) == _poolKey(driver, leading),
        )
        .firstOrNull;
    return switch (window) {
          final window? => resetOf(_member(account, window, now).window),
          null => null,
        } ??
        (1 << 62);
  }

  String sortName(LimitAccount account) =>
      (account.name ?? account.email ?? account.key).toLowerCase();
  final sorted = [...members]
    ..sort((a, b) {
      final sooner = nextReset(a).compareTo(nextReset(b));
      if (sooner != 0) return sooner;
      final named = sortName(a).compareTo(sortName(b));
      return named != 0 ? named : a.key.compareTo(b.key);
    });
  return LimitPool(driver, sorted, _poolWindows(sorted, now));
}

const _cursorWindows = {
  'totalPercentUsed': (
    label: 'Overall',
    description: 'All usage on your plan this billing cycle.',
  ),
  'autoPercentUsed': (
    label: 'Cursor Models',
    description: 'Grok, Composer, and Auto use this allowance.',
  ),
  'apiPercentUsed': (
    label: 'Other Models',
    description:
        'Usage allowance for third-party models such as Claude, GPT, and '
        'Gemini.',
  ),
};

bool _duplicateCursorTotal(LimitPool pool) {
  if (pool.windows.length != 2) return false;
  PoolWindow? named(String id) =>
      pool.windows.where((window) => window.id == id).firstOrNull;
  final total = named('totalPercentUsed');
  final auto = named('autoPercentUsed');
  return total != null &&
      auto != null &&
      total.members.length == auto.members.length &&
      total.members.every(
        (member) => member.account.windows.any(
          (other) =>
              other.id == auto.id &&
              other.kind == auto.kind &&
              other.usedPercent == member.window.usedPercent &&
              resetOf(other) == resetOf(member.window),
        ),
      );
}

List<PoolWindow> displayWindows(LimitPool pool) {
  if (pool.driver != 'cursor') return pool.windows;
  final ids = {for (final window in pool.windows) window.id};
  final hideTotal =
      (ids.contains('autoPercentUsed') && ids.contains('apiPercentUsed')) ||
      _duplicateCursorTotal(pool);
  final order = [..._cursorWindows.keys];
  int rank(PoolWindow window) {
    final at = order.indexOf(window.id);
    return at < 0 ? order.length : at;
  }

  return [
    for (final window in pool.windows)
      if (!hideTotal || window.id != 'totalPercentUsed') window,
  ]..sort((a, b) => rank(a) - rank(b));
}

({String? label, String? description})? cursorWindow(
  PoolWindow window,
  LimitPool pool,
) {
  if (pool.driver != 'cursor') return null;
  final details = _cursorWindows[window.id];
  if (details == null) return null;
  final alone =
      (pool.windows.length == 1 && window.id == 'totalPercentUsed') ||
      _duplicateCursorTotal(pool);
  return alone
      ? (label: null, description: null)
      : (label: details.label, description: details.description);
}

List<String> limitNotices(List<HostLimits> hosts) {
  final keys = LimitKeys(hosts);
  final shown = {
    for (final host in hosts)
      for (final entry in host.limits)
        if (entry.limits.notice == null) keys.row(host, entry),
  };
  return [
    ...{
      for (final host in hosts)
        for (final entry in host.limits)
          if (entry.limits.notice case final notice?
              when !(entry.account?.quiet ?? false) &&
                  (entry.source?.account == null ||
                      shown.add(keys.row(host, entry))))
            '${hosts.length > 1 ? '${host.label} · ' : ''}'
                '${entry.source == null ? entry.provider : hubAccountLabel(entry)}: '
                '$notice',
    },
  ];
}

class ExternalLink {
  ExternalLink(this.driver, this.label, this.url, this.message, this.accounts);

  final String driver;
  final String label;
  final String url;
  final String? message;
  final List<String> accounts;
}

List<ExternalLink> externalUsageLinks(List<HostLimits> hosts) {
  final links = <String, ExternalLink>{};
  for (final host in hosts) {
    for (final entry in host.limits) {
      final account = entry.account;
      final external = account?.external_;
      if (account == null || external == null) continue;
      final key = '${account.driver}\u0000${external.url}';
      final had = links[key];
      links[key] = ExternalLink(
        account.driver,
        external.label,
        external.url,
        had?.message ?? external.message,
        [...?had?.accounts, '${entry.provider} on ${host.label}'],
      );
    }
  }
  return [...links.values];
}

String countdown(int milliseconds) {
  final left = math.max(0, milliseconds);
  final days = left ~/ 86400000;
  final hours = left % 86400000 ~/ 3600000;
  final minutes = left % 3600000 ~/ 60000;
  if (days > 0) return '${days}d ${hours}h';
  if (hours > 0) return '${hours}h ${minutes}m';
  return '${left > 0 ? math.max(1, minutes) : 0}m';
}

String? resetsIn(int? at, int now) {
  if (at == null) return null;
  if (at <= now) return 'resets now';
  if (at - now < 60000) return 'Resets momentarily';
  return 'resets in ${countdown(at - now)}';
}

typedef ResetChoice = ({
  String? creditId,
  String summary,
  String action,
  String confirmation,
  int available,
});

List<ResetChoice> resetCreditChoices(
  BridgeResetCredits credits,
  int now, {
  bool compact = false,
  bool single = false,
}) {
  String? expiry(int? at) => at == null ? null : countdown(at - now);
  if (credits.options case final options? when !single) {
    return [
      for (final option in options)
        (
          creditId: option.creditId,
          summary: [
            option.label,
            '${option.available} left',
            if (expiry(option.expiresAtMs) case final left?) 'expires in $left',
          ].join(' · '),
          action: 'Use',
          confirmation:
              '${option.label}: ${option.description} This cannot be undone.',
          available: option.available,
        ),
    ];
  }
  final count = credits.available;
  final expires = expiry(credits.nextExpiresAtMs);
  final noun = count == 1 ? 'reset credit' : 'reset credits';
  return [
    (
      creditId: null,
      summary: count == 0
          ? 'No reset credits banked'
          : compact
          ? [
              '$count banked',
              if (expires != null) 'expires in $expires',
            ].join(' · ')
          : [
              '$count $noun banked',
              if (expires != null) 'next expires in $expires',
            ].join(' · '),
      action: 'Use reset',
      confirmation:
          'This redeems one credit on your account and clears the current '
          'rate-limit windows. It cannot be undone.',
      available: count,
    ),
  ];
}

String resetOutcome(BridgeResetCreditUse used) =>
    used.warning ??
    switch (used.outcome) {
      'reset' => 'Reset applied. Your windows have cleared.',
      'nothingToReset' => 'Nothing to reset right now.',
      'noCredit' => 'No reset credit left.',
      'alreadyRedeemed' => 'That credit was already redeemed.',
      _ => 'Could not use the reset credit.',
    };
