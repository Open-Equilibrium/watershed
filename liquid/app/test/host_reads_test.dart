import 'dart:async';
import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';

const _box = 'build-box';

class _BusyHost(Iterable<String> ids) extends FakeAgentHost {
  this {
    environment = 'env-box';
    hostName = 'Build box';
    threadList = [for (final id in ids) threadOf(id)];
  }

  Completer<void>? asleep;

  @override
  Future<void> hook(String call) async {
    if (asleep case final asleep?) await asleep.future;
    await super.hook(call);
  }

  final asked = <String, Completer<void>>{};
  int most = 0;

  @override
  Future<void> changeThread(
    String root,
    String id,
    BridgeThreadChange change,
  ) async {
    final answer = asked[id] = Completer();
    most = max(most, asked.values.where((one) => !one.isCompleted).length);
    await answer.future;
    await super.changeThread(root, id, change);
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late FakeAgentHost mac;
  late _BusyHost box;
  late SessionState state;

  final many = [for (var n = 0; n < 20; n++) 'far$n'];

  setUp(() async {
    mac = FakeAgentHost()..threadList = [threadOf('near')];
    box = _BusyHost(many);
    state = SessionState(mac);
    await state.addHost(_box, box);
    await pumpEventQueue();
  });

  HostThread listed(String id) =>
      state.recent.value.singleWhere((listed) => listed.thread.id == id);

  test('A new host is asked at once for all that needs no other answer, and '
      'alone', () async {
    final studio = _BusyHost(['studio'])..environment = 'env-studio';
    await state.startOn('studio');
    state.chooseStartRoot('/work/acme-api');
    await pumpEventQueue();
    for (final call in ['environmentName', 'threads', 'providers']) {
      studio.gates[call] = Completer();
    }
    final asked = {...studio.gates};
    final before = {...mac.reads};
    final linked = state.addHost('studio', studio, machine: 'laptop');
    await pumpEventQueue();
    expect(
      studio.reads.keys,
      containsAll([
        'environmentName',
        'threads',
        'providers',
        'favorites',
        'agents',
      ]),
    );
    for (final one in asked.values) {
      one.complete();
    }
    await linked;
    expect(listed('studio').machine, 'laptop');
    expect(mac.reads['threads'], before['threads']);
    expect(mac.reads['providers'], before['providers']);
  });

  test(
    'A listing is not complete when a host joined that it did not read',
    () async {
      final near = mac.gates['threads'] = Completer();
      final all = state.loadThreads();
      final lab = _BusyHost(['lab'])..environment = 'env-lab';
      final late = lab.gates['threads'] = Completer();
      final joined = state.addHost('lab', lab);
      await pumpEventQueue();
      near.complete();
      expect(await all, isFalse);
      late.complete();
      await joined;
      expect(await state.loadThreads(), isTrue);
    },
  );

  test('A late answer of the host left never picks the model for the next '
      'one', () async {
    box.providerList = [providerOf(instance: 'far-only')];
    mac.providerList = [providerOf(instance: 'near-only')];
    await state.startOn(_box);
    final far = box.gates['providers'] = Completer();
    state.chooseStartRoot('/work/acme-api');
    await pumpEventQueue();
    final near = mac.gates['providers'] = Completer();
    state.chooseStartRoot(null);
    await pumpEventQueue();
    far.complete();
    await pumpEventQueue();
    near.complete();
    await pumpEventQueue();
    expect(state.thread.model.value?.instance, 'near-only');
    expect(state.thread.providers.value.single.instance, 'near-only');
  });

  test('The agents of a connection that ended never come back', () async {
    box.agentList = [agentOf('old')];
    await state.agents.load();
    expect([for (final one in state.agents.list.value) one.name], ['old']);
    await state.removeHost(_box);
    final next = _BusyHost(['far'])
      ..environment = 'env-next'
      ..agentList = [agentOf('new')];
    final slow = next.gates['agents'] = Completer();
    await state.addHost(_box, next);
    await pumpEventQueue();
    expect(state.agents.list.value, isEmpty);
    slow.complete();
    await pumpEventQueue();
    expect(state.agents.list.value.single.name, 'new');
    expect(state.agents.list.value.single.host, same(next));
  });

  test('Starting, changing and removing an agent waits for its own host '
      'only', () async {
    state.chooseStartRoot('/work/acme-api');
    await pumpEventQueue();
    box.asleep = Completer();
    addTearDown(box.asleep!.complete);
    expect(
      await state.agents.start(state.thread, 'Watch the news').within,
      isTrue,
    );
    final started = state.agents.list.value.single;
    await state.agents.update(started, 'rename it', rename: 'watch').within;
    await state.agents.remove(started).within;
    expect(state.agents.list.value, isEmpty);
  });

  test('An own thread action asks no other host', () async {
    final before = {...box.reads};
    final near = state.recent.value.singleWhere((l) => l.thread.id == 'near');
    await state.changeThread(near, .settle);
    await pumpEventQueue();
    expect(box.reads, before);
  });

  test('A bulk failure names the thread that failed', () async {
    final settled = state.changeThreads([
      for (final id in ['far0', 'far1'])
        state.recent.value.singleWhere((listed) => listed.thread.id == id),
    ], .settle);
    await pumpEventQueue();
    box.asked['far0']!.complete();
    box.asked['far1']!.completeError(StateError('one'));
    expect([for (final one in await settled) one.thread.id], ['far1']);
  });
}

extension<T> on Future<T> {
  Future<T> get within => timeout(const Duration(seconds: 5));
}
