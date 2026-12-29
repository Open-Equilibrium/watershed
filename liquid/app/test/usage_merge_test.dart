import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/usage_format.dart';
import 'package:liquid/src/agent/usage_merge.dart';
import 'package:liquid/src/rust/api/usage.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'usage_kit.dart';

HostSummary host(String? address, BridgeUsageSummary summary) =>
    (host: address, label: address ?? 'This Mac', summary: summary);

void main() {
  test('each provider, model and day is added up, with the records that have '
      'no price and the sources that failed', () {
    final merged = mergeUsage([
      host(
        null,
        summaryOf(
          buckets: [
            bucketOf(
              day: '2026-12-07',
              model: 'claude',
              uncached: 10,
              output: 90,
              cost: 1.5,
              records: 3,
            ),
            bucketOf(
              model: 'claude',
              uncached: 10,
              output: 25,
              cost: 0.5,
              records: 2,
              unpriced: 1,
            ),
            bucketOf(
              provider: 'codex',
              model: 'codex',
              uncached: 10,
              records: 2,
              unpriced: 2,
            ),
          ],
          sources: [
            sourceOf(sessions: 4),
            sourceOf(
              provider: 'codex',
              path: '/home/.codex',
              status: 'failed',
              message: 'Could not read the Codex folder.',
            ),
          ],
        ),
      ),
    ]);
    expect((merged.cost, merged.tokens, merged.sessions), (2.0, 145, 5));
    final claude = merged.providers.first;
    expect(
      (claude.provider, claude.tokens, claude.sessions),
      ('claude', 135, 4),
    );
    expect(merged.models.map((model) => model.costUnknown), [false, true]);
    expect((merged.uncached, merged.cached, merged.output), (30, 0, 115));
    expect(merged.daily.map((day) => (day.day, day.tokens)), [
      ('2026-12-07', 100),
      ('2026-12-08', 45),
    ]);
    expect(merged.daily.last.byProvider['codex']!.tokens, 10);
    expect(merged.unpricedShare, 3 / 7);
    expect(
      usageSourceMessages([
        sourceOf(sessions: 4),
        sourceOf(
          provider: 'codex',
          status: 'failed',
          message: 'Could not read the Codex folder.',
        ),
      ]),
      ['Could not read the Codex folder.'],
    );
  });

  test('a transcript directory two hosts read is counted once, from the newest '
      'full scan, and named', () {
    final shared = sourceOf(sessions: 3);
    BridgeUsageSummary scan(int readAt, int tokens) => summaryOf(
      readAt: readAt,
      buckets: [bucketOf(output: tokens, cost: 1)],
      sources: [shared],
    );
    final merged = mergeUsage([
      host(null, scan(1000, 10)),
      host('server', scan(2000, 40)),
    ]);
    expect((merged.tokens, merged.sessions, merged.cost), (40, 3, 1.0));
    expect(merged.duplicateSources, ['This Mac: /home/.claude']);
  });

  test('two machines with the same path are two sources, and one directory '
      'seen through two paths is one', () {
    BridgeUsageSummary scan(BridgeUsageSource source) =>
        summaryOf(buckets: [bucketOf(output: 10)], sources: [source]);
    expect(
      mergeUsage([
        host(null, scan(sourceOf(volume: 'a'))),
        host('server', scan(sourceOf(volume: 'b'))),
      ]).tokens,
      20,
    );
    expect(
      mergeUsage([
        host(null, scan(sourceOf(physical: 'disk'))),
        host('server', scan(sourceOf(path: '/mnt/c', physical: 'disk'))),
      ]).tokens,
      10,
    );
  });

  test('the hour that repeats when clocks go back names its zone', () {
    UsageClock vienna(DateTime at) {
      final summer = at.toUtc().isBefore(.utc(2026, 10, 25, 1));
      return (
        wall: at.toUtc().add(Duration(hours: summer ? 2 : 1)),
        zone: summer ? 'CEST' : 'CET',
      );
    }

    expect(
      [
        for (final hour in ['23', '00', '01', '02'])
          formatUsageHour(
            '2026-10-${hour == '23' ? 24 : 25}T$hour:00:00Z',
            vienna,
          ),
      ],
      ['01:00', '02:00 CEST', '02:00 CET', '03:00'],
    );
  });

  test('a directory two hosts read is named as it is written out, and matched '
      'as it is', () {
    final read = summaryOf(
      buckets: [bucketOf(output: 10, path: '/home/\ufe0f')],
      sources: [sourceOf(path: '/home/\ufe0f', shown: '/home/<U+FE0F>')],
    );
    final merged = mergeUsage([host(null, read), host('server', read)]);
    expect(merged.tokens, 10);
    expect(merged.duplicateSources.single, endsWith(': /home/<U+FE0F>'));
  });

  test('a newer partial scan adds only the cells the full scan lacks', () {
    final merged = mergeUsage([
      host(
        null,
        summaryOf(
          readAt: 1000,
          buckets: [bucketOf(output: 10)],
          sources: [sourceOf()],
        ),
      ),
      host(
        'server',
        summaryOf(
          readAt: 2000,
          buckets: [
            bucketOf(output: 7),
            bucketOf(day: '2026-12-09', output: 5),
          ],
          sources: [sourceOf(status: 'partial', sessions: 2)],
        ),
      ),
    ]);
    expect((merged.tokens, merged.sessions), (15, 2));
  });

  test(
    'a hidden provider leaves the totals, its sessions and its messages',
    () {
      final merged = mergeUsage(
        [
          host(
            null,
            summaryOf(
              buckets: [
                bucketOf(output: 10, cost: 1),
                bucketOf(provider: 'codex', model: 'gpt', output: 5, cost: 2),
              ],
            ),
          ),
        ],
        hidden: {'codex'},
      );
      expect((merged.cost, merged.tokens, merged.sessions), (1.0, 10, 1));
      expect(merged.providers.map((entry) => entry.provider), ['claude']);
    },
  );

  test('cost splits by token type and speed, and keeps what has no split as '
      'other', () {
    final merged = mergeUsage([
      host(
        null,
        summaryOf(
          buckets: [
            bucketOf(
              cost: 10,
              parts: const CategoryCost(
                input: 1,
                cacheRead: 2,
                cacheWrite: 3,
                output: 2,
              ),
              fast: 3,
              ultrafast: 1,
              premium: 0.5,
              saved: 0.25,
              output: 100,
              reasoning: 30,
            ),
          ],
        ),
      ),
    ]);
    expect(merged.categoryCost.unsplit, 2);
    expect(
      (merged.speed.standard, merged.speed.fast, merged.speed.ultrafast),
      (6.0, 3.0, 1.0),
    );
    expect((merged.speed.premium, merged.cacheSavings), (0.5, 0.25));
    expect(merged.reasoning, 30);
  });

  test(
    'a model reports its price per million priced tokens and cache hits',
    () {
      final model = mergeUsage([
        host(
          null,
          summaryOf(
            buckets: [
              bucketOf(
                uncached: 100000,
                cached: 300000,
                output: 600000,
                cost: 3,
                records: 4,
                unpriced: 1,
                unpricedTokens: 250000,
              ),
            ],
          ),
        ),
      ]).models.single;
      expect(model.costPerMillion, 4);
      expect(model.cacheHitRate, 0.75);
    },
  );

  test('malformed records are summed once per source and warned about', () {
    expect(
      usageSourceMessages([
        sourceOf(status: 'partial', malformed: 2, message: 'Scan stopped.'),
        sourceOf(status: 'partial', malformed: 2),
        sourceOf(status: 'ok', message: 'Ignored.'),
        sourceOf(provider: 'cursor', message: 'Cursor keeps no history.'),
      ]),
      [
        'Scan stopped.',
        'Cursor keeps no history.',
        '2 malformed or inconsistent usage record(s) were skipped; usage may '
            'be incomplete.',
      ],
    );
  });
}
