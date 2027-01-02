import 'dart:async';
import 'dart:collection';
import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';

final _lost = StateError('the connection was lost');

class _Host(final Random dice) extends FakeSession {
  var recording = false;
  var connected = true;
  var sequence = 0;
  var written = 0;
  final texts = SplayTreeMap<int, String>();
  int? readFrom;
  final missed = <BridgeEvent>[];
  final pending = <Completer<void>>[];
  final failing = <Completer<void>>[];
  var overlooked = false;

  @override
  Future<void> hook(String call) async {
    if (!recording || call == 'confirmApplied') return super.hook(call);
    if (!connected) throw _lost;
    final answer = Completer<void>();
    pending.add(answer);
    await answer.future;
  }

  List<BridgeTranscriptItem> _read(Iterable<int> ids) => [
    for (final id in ids)
      chatItem(item(id, .assistantMessage), id ~/ 1000, texts[id]!, place: id),
  ];

  Iterable<int> _lastOf(List<int> ids) => ids.skip(max(0, ids.length - 3));

  String? _before(Iterable<int> shown) =>
      shown.isEmpty || shown.first == texts.keys.first
      ? null
      : '${shown.first}';

  int? _start(Iterable<int> shown) =>
      _before(shown) == null ? null : shown.first;

  BridgeSnapshot get now {
    final ids = [...texts.keys];
    final window = _lastOf(ids).firstOrNull ?? 0;
    final from = min(window, readFrom ?? window);
    final shown = ids.where((id) => id >= from);
    return snapshotOf(
      sequence: sequence,
      turns: [...turnList],
      transcript: _read(shown),
      earlier: _before(shown),
      start: _start(shown),
    );
  }

  BridgeEarlierItems _page(String cursor) {
    final shown = _lastOf([
      ...texts.keys.where((id) => id < int.parse(cursor)),
    ]);
    return BridgeEarlierItems(
      transcript: _read(shown),
      earlier: _before(shown),
      start: _start(shown),
      sequence: sequence,
    );
  }

  @override
  Future<BridgeEarlierItems> earlier(String cursor) async {
    final early = dice.nextBool() ? _page(cursor) : null;
    await hook('earlier');
    final page = early ?? _page(cursor);
    final oldest = page.transcript.firstOrNull?.item.id;
    if (oldest != null) readFrom = min(readFrom ?? oldest, oldest);
    return page;
  }

  @override
  void dropEarlier() => readFrom = null;

  @override
  Future<BridgeSnapshot> snapshot() async {
    final early = dice.nextBool() ? now : null;
    await hook('snapshot');
    return early ?? now;
  }

  @override
  Future<BridgeTurnDiff> turnDiff(
    int from,
    int to, {
    required bool hideWhitespace,
  }) async {
    await hook('turnDiff');
    return super.turnDiff(from, to, hideWhitespace: hideWhitespace);
  }

  void say(BridgeEvent event) => connected ? tell(event) : missed.add(event);

  void write([int? before]) {
    final turn = before ?? turnList.length;
    final id = turn * 1000 + ++written;
    texts[id] = '';
    say(
      event(
        .itemStarted,
        ++sequence,
        turn: turn,
        place: id,
        item: item(id, .assistantMessage),
      ),
    );
    grow(id: id);
  }

  void writeBefore() => write(1 + dice.nextInt(turnList.length));

  void growBefore() {
    if (texts.isEmpty) return;
    grow(id: texts.keys.elementAt(dice.nextInt(texts.length)));
  }

  void grow({int? id, bool heard = true}) {
    if (texts.isEmpty) return;
    id ??= texts.keys.last;
    final more = '${dice.nextInt(1000)} ';
    texts[id] = '${texts[id]}$more';
    sequence++;
    if (!heard) {
      overlooked = true;
      return;
    }
    say(
      event(
        .contentDelta,
        sequence,
        item: item(id, .assistantMessage),
        text: more,
      ),
    );
  }

  void sayOverlooked() {
    if (!overlooked) return;
    overlooked = false;
    say(event(.fellBehind, sequence));
  }

  void endTurn() {
    final number = turnList.length;
    turnList = [
      ...turnList.take(number - 1),
      turnOf(number, files: dice.nextInt(100)),
      turnOf(number + 1, status: .running, checkpoint: false),
    ];
    contextWindow = .new(tokens: dice.nextInt(1000), window: 1000);
    repositoryList = [
      .new(
        name: 'repo',
        repositoryPath: '/repo',
        cwd: '/repo',
        isRepository: true,
        changedFiles: dice.nextInt(1000),
        insertions: 0,
        deletions: 0,
      ),
    ];
    changes = [
      .new(
        path: 'file-${dice.nextInt(1000)}',
        shown: 'file',
        status: .modified,
        added: 1,
        removed: 0,
      ),
    ];
    stats = statisticsOf(turns: sequence);
    say(turnsChanged(++sequence, turnList.skip(number - 1).toList()));
    say(event(.turnCompleted, sequence, turn: number));
  }

  void spend() {
    contextWindow = .new(tokens: dice.nextInt(1000), window: 1000);
    stats = statisticsOf(turns: ++sequence);
    say(event(.modelRequestCompleted, sequence, usage: usage(1, 1)));
  }

  void rollBack() {
    if (texts.isEmpty) return;
    texts.remove(texts.keys.last);
    say(event(.rolledBack, ++sequence));
  }

  void rename() {
    sessionTitle = 'Title ${dice.nextInt(1000)}';
    say(event(.threadChanged, ++sequence));
  }

  void answerOne() {
    final from = [pending, failing].where((calls) => calls.isNotEmpty).toList();
    if (from.isEmpty) return;
    final calls = from[dice.nextInt(from.length)];
    final call = calls.removeAt(dice.nextInt(calls.length));
    calls == failing ? call.completeError(_lost) : call.complete();
  }

  void lose() {
    connected = false;
    failing.addAll(pending);
    pending.clear();
  }

  void comeBack() {
    if (connected) return;
    connected = true;
    if (dice.nextInt(4) == 0) {
      tell(
        .new(kind: .fellBehind, sequence: 0, turns: const [], snapshot: now),
      );
    } else {
      missed.forEach(tell);
      tell(event(.agentChanged, 0));
    }
    missed.clear();
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('whatever the connection does, the Chat ends up as a fresh read '
      'shows it', () async {
    for (var seed = 0; seed < 200; seed++) {
      final dice = Random(seed);
      final host = _Host(dice)
        ..turnList = [turnOf(1, status: .running, checkpoint: false)];
      final project = FakeAgentHost(session: host);
      final state = SessionState(project);
      await pumpEventQueue(times: 1);
      await state.openThread(host.id, root: acmeRoot);
      await pumpEventQueue(times: 1);
      final thread = state.thread;
      thread.statistics.addListener(() {});
      thread.diff.changed.addListener(() {});
      await pumpEventQueue(times: 1);
      host.recording = true;
      final changes = [
        host.write,
        host.grow,
        host.writeBefore,
        host.growBefore,
        () => unawaited(thread.loadEarlier()),
        () => unawaited(thread.dropEarlier()),
        () => host.grow(heard: false),
        host.sayOverlooked,
        host.endTurn,
        host.rollBack,
        host.rename,
        host.spend,
        () => unawaited(thread.readChanges()),
      ]..shuffle(dice);
      final steps = [
        ...changes.take(1 + dice.nextInt(changes.length)),
        host.lose,
        host.comeBack,
        host.answerOne,
        host.answerOne,
      ];
      for (var round = 0; round < 6; round++) {
        for (var step = 0; step < 15; step++) {
          steps[dice.nextInt(steps.length)]();
          if (dice.nextBool()) await pumpEventQueue(times: dice.nextInt(2));
        }
        host
          ..comeBack()
          ..sayOverlooked();
        await pumpEventQueue(times: 1);
        for (
          var calls = 0;
          host.pending.length + host.failing.length > 0 || !thread.isWhole;
          calls++
        ) {
          expect(calls, lessThan(400), reason: 'reads without end, seed $seed');
          unawaited(thread.loadEarlier());
          host.answerOne();
          await pumpEventQueue(times: 1);
        }
        final reason = 'seed $seed, round $round';
        expect(
          [
            for (final row in thread.items.value)
              if (row.turnEnd == null) (row.id, row.text.value),
          ],
          [
            for (final MapEntry(:key, :value) in host.texts.entries)
              (key, value),
          ],
          reason: reason,
        );
        expect(thread.turns.value, host.turnList, reason: reason);
        expect(thread.sessionTitle.value, host.sessionTitle, reason: reason);
        expect(thread.repositories.value, host.repositoryList, reason: reason);
        expect(thread.contextWindow.value, host.contextWindow, reason: reason);
        expect(thread.statistics.value, host.stats, reason: reason);
        expect(
          [for (final section in thread.diff.sections.value) ...section.files],
          host.changes,
          reason: reason,
        );
      }
      state.thread.leave();
    }
  });
}
