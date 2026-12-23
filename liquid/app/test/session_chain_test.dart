import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';

import 'core_library.dart';
import 'fake_backend.dart';

final _core = CoreLibrary.instance;
const _seeds = 4;

class _Client(final AgentSession _real) extends FakeSession {
  @override
  Future<BridgeSubscription> subscribe() => _real.subscribe();

  @override
  Stream<BridgeEvent> events(int subscription) =>
      _real.events(id: subscription);

  @override
  Future<void> confirmApplied(int applied) =>
      _real.confirmApplied(applied: applied);

  @override
  Future<BridgeSnapshot> snapshot() => _real.snapshot();

  @override
  Future<BridgeEarlierItems> earlier(String cursor) =>
      _real.earlier(cursor: cursor);

  @override
  void dropEarlier() => _real.dropEarlier();
}

class _Stage(final Directory folder, int seed) {
  final _port = _core.newStage();
  late Map<String, Object?> now;

  this {
    _core.stage(_port, {'do': 'open', 'folder': folder.path, 'some': seed});
    tell('look');
  }

  void tell(String what, {int act = 0, int some = 0}) =>
      now = (_core.stage(_port, {'do': what, 'act': act, 'some': some})! as Map)
          .cast();

  _Client client() => _Client(_core.session(_port));

  void stop() => _core.stage(_port, {'do': 'stop'});
}

Future<void> _pass() async {
  _core.deliver();
  await Future<void>.delayed(const Duration(milliseconds: 1));
}

Future<void> _until(bool Function() done) async {
  final watch = Stopwatch()..start();
  while (!done() && watch.elapsed < const Duration(seconds: 10)) {
    await _pass();
  }
}

Future<ThreadSession> _open(_Stage stage) async {
  final client = stage.client();
  final state = SessionState(FakeAgentHost(session: client));
  await pumpEventQueue();
  final opening = state.openThread(client.id, root: acmeRoot);
  var open = false;
  unawaited(opening.whenComplete(() => open = true));
  await _until(() => open);
  return state.thread;
}

List<Object?> _shown(ThreadSession thread) {
  final rows = thread.items.value.where((row) => row.turnEnd == null);
  final turns = {for (final row in rows) row.turn}.toList()..sort();
  return [
    for (final turn in turns)
      for (final row in rows.where((row) => row.turn == turn))
        [
          turn,
          row.facts.value.target,
          row.text.value,
          row.outcome.value != null,
        ],
  ];
}

void main() {
  test('two clients show what T3 holds, whatever happens during their '
      'reads', () async {
    final folder = Directory.systemTemp.createTempSync('chain');
    addTearDown(() => folder.deleteSync(recursive: true));
    for (var seed = 0; seed < _seeds; seed++) {
      final dice = Random(seed);
      final stage = _Stage(folder.createTempSync(), seed);
      final threads = <ThreadSession>[];
      for (var count = 0; count < 2; count++) {
        threads.add(await _open(stage));
      }
      for (var round = 0; round < 8; round++) {
        stage.tell('hold');
        for (var step = 0; step < 60; step++) {
          final some = dice.nextInt(1000);
          final thread = threads[some % 2];
          switch (dice.nextInt(20)) {
            case < 8:
              stage.tell('act', act: dice.nextInt(12), some: some);
            case < 11:
              stage.tell('send', some: 1 + some % 3);
            case < 13:
              unawaited(thread.loadEarlier());
            case < 15:
              stage.tell('read', some: some);
            case < 17:
              stage.tell('answer', some: some);
            case 17 when some % 5 == 0:
              unawaited(thread.dropEarlier());
            case 18 when some % 7 == 0:
              stage.tell('drop');
            default:
              await _pass();
          }
        }
        stage.tell('release');
        final reason = 'seed $seed, round $round';
        List<Object?> client(ThreadSession thread) => [
          thread.isWhole,
          _shown(thread),
          [for (final asked in thread.requests.value) asked.id]..sort(),
        ];
        List<Object?> truth(ThreadSession thread) {
          stage.tell('send', some: 1 << 20);
          final all = stage.now['shown']! as List;
          final from = max<int>(
            0,
            all.length - max<int>(1, _shown(thread).length),
          );
          return [from == 0, all.sublist(from), stage.now['requests']];
        }

        bool differs() => threads.any(
          (thread) => !equals(truth(thread)).matches(client(thread), {}),
        );
        await _until(() => !differs());
        for (final thread in threads) {
          expect(client(thread), truth(thread), reason: reason);
        }
      }
      for (final thread in threads) {
        thread.leave();
      }
      stage.stop();
    }
  });

  test('a page that is still being read when the earlier turns are dropped '
      'stays away after a reconnect', () async {
    final folder = Directory.systemTemp.createTempSync('chain');
    addTearDown(() => folder.deleteSync(recursive: true));
    final stage = _Stage(folder, 5);
    final thread = await _open(stage);
    final window = _shown(thread);
    unawaited(thread.loadEarlier());
    await _until(() => _shown(thread).length > window.length);
    stage.tell('hold');
    unawaited(thread.loadEarlier());
    await _until(() {
      stage.tell('look');
      return stage.now['waiting'] == 1;
    });
    unawaited(thread.dropEarlier());
    await _until(() => _shown(thread).length == window.length);
    stage.tell('release');
    await _pass();
    stage
      ..tell('act')
      ..tell('drop');
    await _until(() => _shown(thread).any((row) => (row! as List).first == 7));
    expect(_shown(thread), hasLength(window.length));
    expect(thread.isWhole, isFalse);
    thread.leave();
    stage.stop();
  });
}
