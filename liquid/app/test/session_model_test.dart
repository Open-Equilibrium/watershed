import 'dart:async';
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
  final texts = <int, String>{};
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

  BridgeSnapshot get now => snapshotOf(
    sequence: sequence,
    turns: [...turnList],
    transcript: [
      for (final MapEntry(key: id, value: text) in texts.entries)
        chatItem(item(id, .assistantMessage), id ~/ 100, text),
    ],
  );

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

  void write() {
    final turn = turnList.length;
    final id = turn * 100 + ++written;
    texts[id] = '';
    say(
      event(
        .itemStarted,
        ++sequence,
        turn: turn,
        item: item(id, .assistantMessage),
      ),
    );
    grow();
  }

  void grow({bool heard = true}) {
    if (texts.isEmpty) return;
    final id = texts.keys.last;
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
    stats = .new(models: [], tools: [], turns: [], endedMs: sequence);
    say(turnsChanged(++sequence, turnList.skip(number - 1).toList()));
    say(event(.turnCompleted, sequence, turn: number));
  }

  void spend() {
    contextWindow = .new(tokens: dice.nextInt(1000), window: 1000);
    stats = .new(models: [], tools: [], turns: [], endedMs: ++sequence);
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
  test('whatever the connection does, the Chat ends up as a fresh read '
      'shows it', () async {
    for (var seed = 0; seed < 200; seed++) {
      final dice = Random(seed);
      final host = _Host(dice)
        ..turnList = [turnOf(1, status: .running, checkpoint: false)];
      final project = FakeAgentHost(session: host);
      final state = SessionState(project);
      await pumpEventQueue();
      await state.openThread(host.id, root: acmeRoot);
      await pumpEventQueue();
      final thread = state.thread;
      thread.statistics.addListener(() {});
      thread.diff.changed.addListener(() {});
      await pumpEventQueue();
      host.recording = true;
      final changes = [
        host.write,
        host.grow,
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
          if (dice.nextBool()) await pumpEventQueue(times: dice.nextInt(20));
        }
        host
          ..comeBack()
          ..sayOverlooked();
        await pumpEventQueue();
        for (
          var calls = 0;
          host.pending.length + host.failing.length > 0;
          calls++
        ) {
          expect(calls, lessThan(200), reason: 'reads without end, seed $seed');
          host.answerOne();
          await pumpEventQueue();
        }
        final reason = 'seed $seed, round $round';
        expect(
          {
            for (final row in thread.items.value)
              if (row.turnEnd == null) row.id: row.text.value,
          },
          host.texts,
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
