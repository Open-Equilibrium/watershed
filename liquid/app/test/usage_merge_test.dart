import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/usage_format.dart';
import 'package:liquid/src/agent/usage_merge.dart';
import 'package:liquid/src/rust/api/usage.dart';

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
    expect(merged.categoryCost.unsplit, 2);
    final priced = summaryOf(
      buckets: [bucketOf(output: 10, cost: 3, unpricedTokens: 4)],
    );
    expect(mergeUsage([host(null, priced)]).models.single.costPerMillion, 5e5);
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
    BridgeUsageSummary seen(String path) => summaryOf(
      buckets: [bucketOf(output: 10)],
      sources: [sourceOf(path: path, physical: 'disk')],
    );
    final once = [host(null, seen('/a')), host('server', seen('/mnt/c'))];
    expect(mergeUsage(once).tokens, 10);
    BridgeUsageSummary scan(int readAt, int output) => summaryOf(
      readAt: readAt,
      buckets: [bucketOf(output: output)],
      sources: [sourceOf()],
    );
    final twice = [host(null, scan(1000, 10)), host('server', scan(2000, 40))];
    expect(mergeUsage(twice).tokens, 40);
  });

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
