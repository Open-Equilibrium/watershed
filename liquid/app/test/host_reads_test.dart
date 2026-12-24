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
}
