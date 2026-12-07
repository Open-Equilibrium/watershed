import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/thread_list.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';

// Tuesday 8 December 2026, 10:00.
final _now = DateTime(2026, 12, 8, 10);
final _later = _now.add(const Duration(days: 2)).millisecondsSinceEpoch;
final _earlier = _now.subtract(const Duration(hours: 1)).millisecondsSinceEpoch;

HostThread _listed(String id, BridgeThreadPlacement placement) => HostThread(
  address: null,
  root: '/work',
  thread: threadOf(id, placement: placement),
);

List<String> _ids(List<HostThread> rows) => [
  for (final row in rows) row.thread.id,
];

void main() {
  test('a thread sits in the first section that holds it, snooze first', () {
    final list = partitionThreads([
      _listed('snoozed', placementOf(snoozedUntilMs: _later)),
      _listed('settled', placementOf(settled: true, pinned: true)),
      _listed('pinned', placementOf(pinned: true)),
      _listed('working', placementOf(working: true)),
      _listed('active', placementOf()),
      _listed('raised', placementOf(snoozedUntilMs: _later, raisedHand: true)),
      _listed('woken', placementOf(snoozedUntilMs: _earlier)),
    ], _now);
    expect(_ids(list.snoozed), ['snoozed']);
    expect(_ids(list.settled), ['settled']);
    expect(_ids(list.pinned), ['pinned']);
    expect(_ids(list.working), ['working']);
    expect(_ids(list.active), ['active', 'raised', 'woken']);
  });

  test('each section orders as T3 Code orders it', () {
    final list = partitionThreads([
      _listed('b', placementOf(pinned: true, pinOrderKey: 'c')),
      _listed('a', placementOf(pinned: true, pinOrderKey: 'b')),
      _listed('old', placementOf(pinned: true, createdMs: 1)),
      _listed('new', placementOf(pinned: true, createdMs: 2)),
      _listed('quiet', placementOf(inboxMs: 1)),
      _listed('busy', placementOf(inboxMs: 5)),
      _listed('w1', placementOf(working: true, sentMs: 3)),
      _listed('w2', placementOf(working: true, sentMs: 7)),
      _listed('s-late', placementOf(snoozedUntilMs: _later)),
      _listed('s-soon', placementOf(snoozedUntilMs: _later - 1000)),
      _listed('done-late', placementOf(settled: true, settledMs: 9)),
      _listed('done-early', placementOf(settled: true, settledMs: 3)),
    ], _now);
    expect(_ids(list.pinned), ['a', 'b', 'new', 'old']);
    expect(_ids(list.active), ['busy', 'quiet']);
    expect(_ids(list.working), ['w2', 'w1']);
    expect(_ids(list.snoozed), ['s-soon', 's-late']);
    expect(_ids(list.settled), ['done-late', 'done-early']);
    expect(_ids(list.ordered), [
      'a',
      'b',
      'new',
      'old',
      'busy',
      'quiet',
      'w2',
      'w1',
      's-soon',
      's-late',
      'done-late',
      'done-early',
    ]);
  });

  test('snooze offers T3 Code’s presets from the time of day, then '
      'Indefinitely', () {
    expect(
      [
        for (final preset in snoozePresets(_now))
          (preset.label, preset.whenLabel),
      ],
      [
        ('In 1 hour', '11:00 AM'),
        ('In 3 hours', '1:00 PM'),
        ('This evening', '6:00 PM'),
        ('Tomorrow', '9:00 AM'),
        ('Next week', 'Mon 9:00 AM'),
        ('Indefinitely', ''),
      ],
    );
    expect(
      [
        for (final preset in snoozePresets(DateTime(2026, 12, 8, 19)))
          preset.label,
      ],
      isNot(contains('This evening')),
      reason: 'a time of day that has passed is left out',
    );
  });

  test('the wake label counts minutes, hours and days, and an indefinite '
      'snooze shows ∞', () {
    final now = _now.millisecondsSinceEpoch;
    expect(snoozeWakeLabel(now + 30 * 60000, _now), '30m');
    expect(snoozeWakeLabel(now + 90 * 60000, _now), '2h');
    expect(snoozeWakeLabel(now + 3 * 24 * 60 * 60000, _now), '3d');
    expect(
      snoozeWakeLabel(
        DateTime.utc(9999, 12, 31, 23, 59, 59).millisecondsSinceEpoch,
        _now,
      ),
      '∞',
    );
  });
}
