import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/usage_limits.dart';
import 'package:liquid/src/agent/usage_quotas.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/usage.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'usage_kit.dart';

final _now = DateTime.utc(2026, 12, 8, 12).millisecondsSinceEpoch;
const _hour = 3600000;

BridgeUsageWindow window(
  String id, {
  String kind = 'session',
  double used = 0,
  int? resetsIn,
  int? minutes,
  String? label,
}) => BridgeUsageWindow(
  id: id,
  kind: kind,
  usedPercent: used,
  durationMins: minutes,
  windowEndMs: resetsIn == null ? null : _now + resetsIn,
  label: label ?? id,
  remainingPercent: (100 - used).round(),
);

List<LimitAccount> collect(Map<String?, List<BridgeProviderLimits>> hosts) =>
    collectLimitAccounts([
      for (final MapEntry(:key, :value) in hosts.entries)
        (
          host: key,
          environment: 'env-$key',
          label: key ?? 'This Mac',
          limits: value,
        ),
    ]);

void main() {
  test('one login on two hosts is one account, read from the newest check and '
      'redeemed where its credits are', () {
    final accounts = collect({
      null: [
        limitsOf(
          email: 'a@b.c',
          checkedAt: 2000,
          windows: [window('five_hour', used: 40)],
        ),
      ],
      'server': [
        limitsOf(
          instance: 'work',
          email: 'A@b.c ',
          checkedAt: 1000,
          windows: [window('five_hour', used: 10)],
          credits: creditsOf(available: 2),
        ),
      ],
    });
    final account = accounts.single;
    expect(account.windows.single.usedPercent, 40);
    expect(account.hosts, ['This Mac', 'server']);
    expect(account.credits?.available, 2);
    expect((account.redeem.host, account.redeem.instance), ('server', 'work'));
  });

  test('logins that name no account stay apart, and one with a notice is left '
      'out of the pools', () {
    final accounts = collect({
      null: [
        limitsOf(windows: [window('five_hour')]),
        limitsOf(instance: 'other', windows: [window('five_hour')]),
        limitsOf(instance: 'quiet', notice: 'No limits reported.'),
      ],
    });
    expect(accounts, hasLength(2));
  });

  test('a pool weighs accounts by their plan, names when room returns and how '
      'much of the pool it restores', () {
    final pool = collectLimitPools(
      collect({
        null: [
          limitsOf(
            email: 'big@b.c',
            plan: 'Max',
            windows: [
              window('five_hour', used: 20, resetsIn: _hour, minutes: 300),
            ],
          ),
          limitsOf(
            instance: 'small',
            email: 'small@b.c',
            plan: 'Pro',
            windows: [
              window('five_hour', used: 80, resetsIn: 2 * _hour, minutes: 300),
            ],
          ),
        ],
      }),
      _now,
    ).single;
    final session = pool.windows.single;
    expect((session.usedPercent, session.remainingPercent), (30, 70));
    expect(session.resets.map((reset) => reset.restores), [17, 13]);
    expect(session.resets.first.member.account.email, 'big@b.c');
    expect(session.pace, BridgePace.under);
  });

  test('a spent weekly window holds the session window until it resets', () {
    final pool = collectLimitPools(
      collect({
        null: [
          limitsOf(
            email: 'a@b.c',
            windows: [
              window(
                'seven_day',
                kind: 'weekly',
                used: 100,
                resetsIn: 5 * _hour,
              ),
              window('five_hour', used: 30, resetsIn: _hour, minutes: 300),
            ],
          ),
        ],
      }),
      _now,
    ).single;
    expect(pool.windows.map((window) => window.kind), ['session', 'weekly']);
    final session = pool.windows.first;
    expect(session.remainingPercent, 0);
    expect(session.resets.single.at, _now + 5 * _hour);
  });

  test('Cursor hides its total next to the two allowances it sums', () {
    final pool = collectLimitPools(
      collect({
        null: [
          limitsOf(
            driver: 'cursor',
            email: 'a@b.c',
            windows: [
              window('apiPercentUsed', kind: 'monthly', used: 5),
              window('totalPercentUsed', kind: 'monthly', used: 10),
              window('autoPercentUsed', kind: 'monthly', used: 20),
            ],
          ),
        ],
      }),
      _now,
    ).single;
    expect(
      displayWindows(pool).map((window) => cursorWindow(window, pool)?.label),
      ['Cursor Models', 'Other Models'],
    );
  });

  test('a bare unsupported account is quiet, any other notice names it, and an '
      'external usage link is listed once with its accounts', () {
    const link = ExternalUsage(label: 'ChatGPT', url: 'https://x.test');
    final hosts = [
      (
        host: null as String?,
        environment: null as String?,
        label: 'This Mac',
        limits: [
          limitsOf(name: 'Codex', notice: 'Not for this login.', quiet: true),
          limitsOf(instance: 'b', name: 'Claude', notice: 'Token expired.'),
          limitsOf(instance: 'c', name: 'Work', external: link),
        ],
      ),
      (
        host: 'server' as String?,
        environment: null as String?,
        label: 'server',
        limits: [limitsOf(name: 'Work', external: link)],
      ),
    ];
    expect(limitNotices(hosts), ['This Mac · Claude: Token expired.']);
    final listed = externalUsageLinks(hosts).single;
    expect(listed.accounts, ['Work on This Mac', 'Work on server']);
  });

  test('a reset credit is offered with T3\'s words, and its confirmation names '
      'the chosen credit', () {
    final banked = resetCreditChoices(
      creditsOf(available: 2, expiresAt: _now + 26 * _hour),
      _now,
    ).single;
    expect(
      (banked.summary, banked.action, banked.creditId),
      ('2 reset credits banked · next expires in 1d 2h', 'Use reset', null),
    );
    expect(
      banked.confirmation,
      'This redeems one credit on your account and clears the current '
      'rate-limit windows. It cannot be undone.',
    );
    final option = resetCreditChoices(
      creditsOf(
        available: 1,
        options: const [
          ResetCreditOption(
            creditId: 'weekly',
            label: 'Weekly reset',
            description: 'Clears the weekly window.',
            available: 1,
          ),
        ],
      ),
      _now,
    ).single;
    expect(
      (option.summary, option.action, option.creditId),
      ('Weekly reset · 1 left', 'Use', 'weekly'),
    );
    expect(
      option.confirmation,
      'Weekly reset: Clears the weekly window. This cannot be undone.',
    );
  });

  test('a countdown reads as T3 writes it', () {
    expect(resetsIn(_now - 1, _now), 'resets now');
    expect(resetsIn(_now + 30000, _now), 'Resets momentarily');
    expect(resetsIn(_now + 5 * 60000, _now), 'resets in 5m');
    expect(resetsIn(_now + 2 * _hour + 5 * 60000, _now), 'resets in 2h 5m');
    expect(resetsIn(_now + 49 * _hour, _now), 'resets in 2d 1h');
    expect(resetsIn(null, _now), isNull);
  });

  test('a login that a hub also pools is one account, its credit spent '
      'through the hub', () {
    final account = collect({
      null: [
        limitsOf(
          email: 'a@b.c',
          checkedAt: 2000,
          windows: [window('five_hour', used: 40)],
          credits: creditsOf(available: 1),
        ),
        limitsOf(
          instance: 'one',
          email: 'a@b.c',
          checkedAt: 1000,
          windows: [window('five_hour', used: 10)],
          credits: creditsOf(available: 1, next: 'credit-1'),
          source: hubOf(),
        ),
      ],
    }).single;
    expect(account.windows.single.usedPercent, 40);
    expect(account.hosts, ['This Mac']);
    expect(account.sourceLabel, isNull);
    expect(
      (account.redeem.source, account.redeem.instance, account.hubCredit),
      ('team', 'one', 'credit-1'),
    );
    expect(account.choices(_now).single.action, 'Use reset');
  });

  test('an account only a hub knows names the hub, and offers no reset the '
      'hub cannot spend', () {
    final account = collect({
      null: [
        limitsOf(
          instance: 'one',
          name: 'a@b.c',
          email: 'a@b.c',
          windows: [window('five_hour')],
          credits: creditsOf(available: 1),
          source: hubOf(),
        ),
      ],
    }).single;
    expect(account.hosts, isEmpty);
    expect(account.sourceLabel, 'Team hub');
    expect(account.choices(_now), isEmpty);
  });

  test('a login in two workspaces of one address stays two accounts', () {
    final accounts = collect({
      null: [
        for (final workspace in ['w1', 'w2'])
          limitsOf(
            instance: workspace,
            email: 'a@b.c',
            workspace: workspace,
            windows: [window('five_hour')],
            source: hubOf(account: workspace),
          ),
      ],
    });
    expect(accounts, hasLength(2));
  });

  test('a hub that does not answer says so once, by its own name', () {
    final failed = limitsOf(
      name: 'Team hub',
      notice: 'The hub did not answer.',
      source: hubOf(account: null, failed: true),
    );
    expect(
      limitNotices([
        (
          host: null,
          environment: null,
          label: 'This Mac',
          limits: [failed, failed],
        ),
      ]),
      ['Team hub: The hub did not answer.'],
    );
  });

  List<HostLimits> quotaHosts(String? endpoint) => [
    for (final (at, host) in [null, 'server'].indexed)
      (
        host: host,
        environment: 'env-$host',
        label: host ?? 'This Mac',
        limits: [
          limitsOf(
            name: 'Team',
            checkedAt: at,
            windows: [window('five_hour', used: 10.0 * at)],
            source: quotaOf(endpoint: endpoint),
          ),
        ],
      ),
  ];

  test('one quota address on two hosts is one source, read from the newest '
      'check', () {
    final source = quotaSources(quotaHosts('https://quota.example.com')).single;
    expect(source.label, 'Quota page');
    expect(source.accounts.single.limits.windows.single.usedPercent, 10);
  });

  test('a quota address local to its host is that host\'s own source', () {
    expect(
      quotaSources(quotaHosts('http://127.0.0.1:9000')).map((s) => s.label),
      ['This Mac · Quota page', 'server · Quota page'],
    );
  });

  group('a provider sent through a hub', () {
    HostLimits through(List<BridgeProviderLimits> hub) => (
      host: null,
      environment: null,
      label: 'This Mac',
      limits: [
        limitsOf(endpoint: 'https://hub.example.com', notice: 'No login.'),
        limitsOf(
          instance: 'direct',
          email: 'direct@b.c',
          windows: [window('five_hour')],
        ),
        ...hub,
      ],
    );
    BridgeProviderLimits pooled(
      String email, {
      List<String>? models,
      String driver = 'claudeAgent',
    }) => limitsOf(
      driver: driver,
      instance: email,
      email: email,
      windows: [window('five_hour')],
      source: hubOf(account: email, models: models),
    );
    List<String?> shown(HostLimits host, String? model) => [
      for (final account in limitsReport(
        host,
        'claudeAgent',
        instance: 'claude',
        model: model,
      ).accounts)
        account.email,
    ];

    test('shows the accounts that serve its model', () {
      final host = through([
        pooled('opus@b.c', models: ['opus']),
        pooled('sonnet@b.c', models: ['sonnet']),
        pooled('grok@b.c', driver: 'grok', models: ['grok-5']),
      ]);
      expect(shown(host, 'opus[1m]'), ['opus@b.c']);
      expect(shown(host, 'grok-5'), ['grok@b.c']);
    });

    test('shows the accounts of its driver when none lists the model', () {
      final host = through([
        pooled('a@b.c'),
        pooled('grok@b.c', driver: 'grok'),
      ]);
      expect(shown(host, 'opus'), ['a@b.c']);
    });
  });
}
