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
import 'focus_kit.dart';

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

Future<void> _until(String what, bool Function() came) =>
    answerOutside(what, () {
      _core.deliver();
      return came();
    });

Future<void> _within(String what, Future<Object?> work) async {
  var done = false;
  unawaited(work.whenComplete(() => done = true));
  await _until(what, () => done);
}

Future<ThreadSession> _open(_Stage stage) async {
  final client = stage.client();
  final state = SessionState(FakeAgentHost(session: client));
  await pumpEventQueue();
  await _within(
    'The thread',
    state.openThread(client.id, root: acmeRoot),
  );
  return state.thread;
}

List<Object?> _shown(ThreadSession thread) => [
  for (final row in thread.items.value)
    if (row.turnEnd == null)
      [
        row.turn,
        row.facts.value.target,
        row.text.value,
        row.outcome.value != null,
      ],
];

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
      final finding = <ThreadSession>{};
      for (final thread in threads) {
        void readOn() {
          if (thread.earlier.value == .more && finding.contains(thread)) {
            unawaited(thread.loadEarlier());
          }
        }

        thread.earlier.addListener(readOn);
      }
      for (var round = 0; round < 8; round++) {
        stage.tell('hold');
        var broken = false;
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
            case 17 when some % 5 == 1:
              finding.add(thread);
              unawaited(thread.loadEarlier());
            case 17 when some % 5 == 2:
              broken = true;
              stage.tell('break', some: some);
            case 17 when some % 5 == 0:
              finding.remove(thread);
              unawaited(thread.dropEarlier());
            case 18 when some % 7 == 0:
              stage.tell('drop');
            default:
              _core.deliver();
              await pumpEventQueue();
          }
        }
        stage.tell('release');
        if (broken) {
          await _until('The reconnect', () {
            stage.tell('look');
            return stage.now['reconnected']! as bool;
          });
          stage.tell('drop');
        }
        final reason = 'seed $seed, round $round';
        List<Object?> client(ThreadSession thread) => [
          thread.isWhole,
          _shown(thread),
          [for (final asked in thread.requests.value) asked.id]..sort(),
        ];
        List<Object?> truth(ThreadSession thread) {
          stage.tell('send', some: 1 << 20);
          final from = int.parse(thread.cursor ?? '0');
          final shown = [
            for (final [place as int, ...row] in stage.now['shown']! as List)
              if (place >= from) row,
          ];
          return [thread.cursor == null, shown, stage.now['requests']];
        }

        bool differs() => threads.any(
          (thread) => !equals(truth(thread)).matches(client(thread), {}),
        );
        try {
          await _until('What T3 holds in $reason', () => !differs());
        } finally {
          for (final thread in threads) {
            expect(client(thread), truth(thread), reason: reason);
          }
        }
      }
      for (final thread in threads) {
        thread.leave();
      }
      stage.stop();
    }
  });

  test('a page that fails during a reconnect or a reload leaves the Chat at '
      'its newest turns and up to date', () async {
    for (final way in ['reconnect', 'reload']) {
      final folder = Directory.systemTemp.createTempSync('chain');
      addTearDown(() => folder.deleteSync(recursive: true));
      final stage = _Stage(folder, 5);
      final thread = await _open(stage);
      final window = _shown(thread).length;
      await _within('The earlier page', thread.loadEarlier());
      expect(_shown(thread).length, greaterThan(window));
      stage.tell('hold');
      if (way == 'reconnect') {
        stage.tell('drop');
      } else {
        stage
          ..tell('act', act: 1)
          ..tell('send', some: 9);
      }
      await _until('The window', () {
        if (stage.now['waiting'] as int > 0) stage.tell('break');
        stage.tell('look');
        return _shown(thread).length <= window;
      });
      stage
        ..tell('release')
        ..tell('act')
        ..tell('send', some: 9);
      await _until(
        'The new message',
        () => _shown(thread).any((row) => (row! as List)[2] == 'ask 7'),
      );
      final shown = [
        for (final [place as int, ...row] in stage.now['shown']! as List)
          if (place >= int.parse(thread.cursor!)) row,
      ];
      expect(_shown(thread), shown, reason: way);
      thread.leave();
      stage.stop();
    }
  });

  test('a stage that is not open says so', () {
    final port = _core.newStage();
    final isSaid = throwsA(
      isA<StateError>().having((error) => error.message, 'message', 'no stage'),
    );
    expect(() => _core.session(port), isSaid);
    expect(() => _core.stage(port, {'do': 'send'}), isSaid);
  });

  test('a page that is still being read when the earlier turns are dropped '
      'stays away after a reconnect', () async {
    final folder = Directory.systemTemp.createTempSync('chain');
    addTearDown(() => folder.deleteSync(recursive: true));
    final stage = _Stage(folder, 5);
    final thread = await _open(stage);
    final window = _shown(thread);
    unawaited(thread.loadEarlier());
    await _until(
      'The earlier page',
      () => _shown(thread).length > window.length,
    );
    stage.tell('hold');
    unawaited(thread.loadEarlier());
    await _until('The held page', () {
      stage.tell('look');
      return stage.now['waiting'] == 1;
    });
    unawaited(thread.dropEarlier());
    await _until('The window', () => _shown(thread).length == window.length);
    stage.tell('release');
    await _until('The released page', () {
      stage.tell('look');
      return stage.now['waiting'] == 0;
    });
    stage
      ..tell('act')
      ..tell('drop');
    await _until(
      'The new turn',
      () => _shown(thread).any((row) => (row! as List).first == 7),
    );
    expect(_shown(thread), hasLength(window.length));
    expect(thread.isWhole, isFalse);
    thread.leave();
    stage.stop();
  });
}
