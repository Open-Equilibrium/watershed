import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/scheduled_tasks.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'scheduled_tasks_kit.dart';

class _Readings<T>(final T Function(BridgeAutomation routine) _listed) {
  final all = <StreamController<T>>[];

  Iterable<int> get open => [
    for (final (index, reading) in all.indexed)
      if (reading.hasListener) index,
  ];

  Stream<T> start() {
    all.add(StreamController());
    return all.last.stream;
  }

  Future<void> tell(int reading, String createdAt) {
    all[reading].add(
      _listed(scheduledTaskOf('r1', 'News').automation.copyMade(createdAt)),
    );
    return pumpEventQueue();
  }

  Future<void> fail(int reading) {
    all[reading].addError('T3 did not answer.');
    unawaited(all[reading].close());
    return pumpEventQueue();
  }
}

class _Session({super.id}) extends FakeSession {
  final readings = _Readings((routine) => [routine]);

  @override
  Stream<List<BridgeAutomation>> automations() =>
      refuses ? throw StateError('refused') : readings.start();
}

class _Host({super.session}) extends FakeAgentHost {
  final readings = _Readings(
    (routine) => BridgeScheduledTasks(
      tasks: [BridgeScheduledTask(automation: routine, prompt: '')],
      mayMiss: const [],
    ),
  );

  @override
  Stream<BridgeScheduledTasks> scheduledTasks() => readings.start();
}

void _listen() {}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  late _Session session;
  late _Host host;
  late SessionState state;

  Future<void> refresh() async {
    host.failures['runScheduledTask'] = FakeAgentHost.changed;
    await state.scheduledTasks.run(
      state.scheduledTasks.hosts.first,
      scheduledTaskOf('r1', 'News').automation,
    );
    await pumpEventQueue();
  }

  String inDetails() => state.thread.automations.value.single.createdAt;

  List<String?> listed() => [
    for (final host in state.scheduledTasks.hosts)
      host.tasks?.single.automation.createdAt,
  ];

  Iterable<String> warnings() => [
    for (final notice in state.notices.value)
      if (notice.text.contains('the scheduled tasks')) notice.text,
  ];

  setUp(() async {
    session = _Session();
    host = _Host(session: session)
      ..threadList = [threadOf('thread-1'), threadOf('thread-2')];
    state = SessionState(host);
    addTearDown(state.dispose);
    state.scheduledTasks.addListener(_listen);
    addTearDown(() => state.scheduledTasks.removeListener(_listen));
    await state.loadStart();
    await state.openThread('thread-1', root: acmeRoot);
    await pumpEventQueue();
    await session.readings.tell(0, 'first');
    await host.readings.tell(0, 'first');
  });

  test('the details follow the earlier reading until the next one answers, and '
      'refreshes meanwhile lead to one more', () async {
    for (var i = 0; i < 3; i++) {
      await refresh();
    }
    expect(session.readings.open, [0, 1]);
    await session.readings.tell(0, 'news');
    expect(inDetails(), 'news');
    await session.readings.tell(1, 'second');
    expect(session.readings.open, [1, 2]);
    await session.readings.tell(2, 'third');
    await session.readings.tell(2, 'later');
    expect(inDetails(), 'later');
    expect(session.readings.open, [2]);
    expect(warnings(), isEmpty);
  });

  test('a failed refresh of the details is told once, keeps the earlier '
      'reading and does not hold up the next', () async {
    await refresh();
    await refresh();
    await session.readings.fail(1);
    expect(warnings(), [
      'Could not read the scheduled tasks: T3 did not answer.',
    ]);
    await session.readings.tell(0, 'news');
    expect(inDetails(), 'news');
    await session.readings.tell(2, 'third');
    expect(inDetails(), 'third');
    expect(session.readings.open, [2]);
    session.closed = true;
    await refresh();
    expect(warnings().last, contains('Bad state: refused'));
    expect(warnings(), hasLength(2));
  });

  test('a refusal that comes after its host failed starts and tells nothing, '
      'and the thread is read again once the host answers', () async {
    final gate = host.gates['runScheduledTask'] = Completer();
    final refused = refresh();
    await pumpEventQueue();
    state.failHost(null, 'gone');
    gate.complete();
    await refused;
    expect(session.readings.all, hasLength(1));
    expect(warnings(), isEmpty);
    final again = _Session();
    await state.addHost(
      null,
      _Host(session: again)..threadList = host.threadList,
    );
    await pumpEventQueue();
    await again.readings.tell(0, 'again');
    expect(inDetails(), 'again');
  });

  test('a thread that is left or ended leaves its readings and asks no more, '
      'also when one is silent', () async {
    await refresh();
    await refresh();
    final other = host.session = _Session(id: 'thread-2');
    await state.openThread('thread-2', root: acmeRoot);
    await pumpEventQueue();
    await other.readings.tell(0, 'other');
    expect(session.readings.open, isEmpty);
    expect(session.readings.all, hasLength(2));
    expect(inDetails(), 'other');
    expect(warnings(), isEmpty);
    final thread = state.thread;
    await state.addHost(null, FakeAgentHost()..environment = 'env-other');
    unawaited(thread.readAutomations());
    await pumpEventQueue();
    expect(thread.session, isNull);
    expect(other.readings.open, isEmpty);
    expect(other.readings.all, hasLength(1));
  });

  test('a refresh of the list takes the place of a silent reading, and that of '
      'another host goes on', () async {
    final other = _Host()..environment = 'env-other';
    await state.addHost('ssh:other', other);
    await pumpEventQueue();
    await refresh();
    await refresh();
    expect(host.readings.open, [2]);
    expect(other.readings.open, [0]);
    await host.readings.tell(1, 'silent until now');
    await host.readings.tell(2, 'third');
    await other.readings.tell(0, 'other');
    expect(listed(), ['third', 'other']);
  });

  test('a list that cannot be read says so until the next reading '
      'answers', () async {
    await refresh();
    await host.readings.fail(1);
    final shown = state.scheduledTasks.hosts.single;
    expect(shown.problem, 'T3 did not answer.');
    await refresh();
    await host.readings.tell(2, 'third');
    expect(shown.problem, isNull);
    expect(listed(), ['third']);
  });
}
