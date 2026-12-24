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

  Set<String> shown() => {
    for (final listed in state.recent.value) listed.thread.id,
  };

  test('An own action shows at once and asks no other host', () async {
    box.gates['threads'] = Completer();
    final before = {...box.reads};
    expect(await state.changeThread(listed('near'), .settle), isTrue);
    expect(listed('near').thread.placement.settled, isTrue);
    await state.archive(listed('near'), archived: true);
    expect(listed('near').thread.archived, isTrue);
    expect(box.reads, before);
  });

  test('Every host shows its threads as soon as it answers', () async {
    final slow = box.gates['threads'] = Completer();
    mac.threadList = [threadOf('near'), threadOf('new')];
    box.threadList = [threadOf('far new')];
    final all = state.loadThreads();
    await pumpEventQueue();
    expect(shown(), {'near', 'new', ...many});
    slow.complete();
    expect(await all, isTrue);
    expect(shown(), {'near', 'new', 'far new'});
  });

  test('A slow host keeps neither the models nor the agents of another '
      'waiting', () async {
    mac
      ..providerList = [providerOf(instance: 'other')]
      ..agentList = [agentOf('helper')];
    box
      ..gates['threads'] = Completer()
      ..gates['agents'] = Completer();
    unawaited(state.loadStart());
    await pumpEventQueue();
    expect(state.thread.providers.value.single.instance, 'other');
    expect(state.agents.list.value.single.name, 'helper');
  });

  test('Many selected threads go out together, a few at a time, and a '
      'failure names its thread', () async {
    final settled = state.changeThreads([
      for (final id in many) listed(id),
    ], .settle);
    await pumpEventQueue();
    expect(box.asked.keys, many.take(8));
    box.asked['far5']!.completeError(StateError('five'));
    await pumpEventQueue();
    box.asked['far2']!.completeError(StateError('two'));
    while (box.asked.values.any((one) => !one.isCompleted)) {
      for (final one in box.asked.values) {
        if (!one.isCompleted) one.complete();
      }
      await pumpEventQueue();
    }
    final failed = await settled;
    expect([for (final one in failed) one.thread.id], ['far2', 'far5']);
    expect(box.most, 8);
    expect(
      state.notice.value!.text,
      'Failed to settle 2 threads. '
      '“far2” on Build box: Bad state: two; '
      '“far5” on Build box: Bad state: five',
    );
    expect({
      for (final id in many)
        if (listed(id).thread.placement.settled) id,
    }, many.toSet().difference({'far2', 'far5'}));
  });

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

  test('An answer about agents counts until its own host gave a newer '
      'one', () async {
    box.agentList = [agentOf('far')];
    final first = box.gates['agents'] = Completer();
    unawaited(state.agents.load());
    await pumpEventQueue();
    box
      ..gates['agents'] = Completer()
      ..failures['agents'] = StateError('busy');
    final second = box.gates['agents']!;
    unawaited(state.agents.load());
    await pumpEventQueue();
    second.complete();
    await pumpEventQueue();
    first.complete();
    await pumpEventQueue();
    expect(state.agents.list.value.single.name, 'far');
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

  for (final first in ['threads', 'providers']) {
    test('A lost host is reported once, its $first failing first', () async {
      state.chooseStartRoot('/work/acme-api');
      await pumpEventQueue();
      final told = state.notices.value.length;
      final other = mac.gates[first == 'threads' ? 'providers' : 'threads'] =
          Completer();
      for (final call in ['threads', 'providers', 'favorites']) {
        mac.failures[call] = StateError('gone');
      }
      unawaited(state.loadStart());
      await pumpEventQueue();
      other.complete();
      await pumpEventQueue();
      expect(state.answers(null), isFalse);
      expect(state.notices.value.skip(told).map((one) => one.text), isEmpty);
    });
  }
}

extension<T> on Future<T> {
  Future<T> get within => timeout(const Duration(seconds: 5));
}
