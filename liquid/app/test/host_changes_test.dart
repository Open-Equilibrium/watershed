import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/tabs/open_tabs.dart';
import 'package:liquid/src/agent/tabs/tab_place.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';

const _addresses = [null, 'box', 'lab'];
const _root = '/work/acme-api';

class _Machine(final String id) {
  var up = true;
  var made = 0;
  late var threads = [for (var n = 0; n < 3; n++) threadOf('$id-t${made++}')];
  late var agents = [agentOf('$id-a${made++}')];
  late var providers = [providerOf(instance: id, name: '$id-p${made++}')];

  void change() {
    threads = [...threads, threadOf('$id-t${made++}')];
    agents = [agentOf('$id-a${made++}')];
    providers = [providerOf(instance: id, name: '$id-p${made++}')];
  }
}

class _Link(final _Machine machine, final _Changes run) extends FakeAgentHost {
  this {
    environment = 'env-${machine.id}';
    hostName = machine.id;
  }

  bool get _gone => closed || !machine.up;

  @override
  List<BridgeThreadSummary> get threadList => machine.threads;

  @override
  set threadList(List<BridgeThreadSummary> next) => machine.threads = next;

  @override
  List<BridgeAgent> get agentList => machine.agents;

  @override
  set agentList(List<BridgeAgent> next) => machine.agents = next;

  @override
  Future<void> hook(String call) async {
    if (!_gone) await run.pause();
    if (_gone) throw StateError('${machine.id} is gone');
  }

  @override
  List<BridgeProvider> get providerList => machine.providers;

  Future<T> _told<T>(Future<T> answer) async {
    final told = await answer;
    await hook('answer');
    return told;
  }

  @override
  Future<List<BridgeHostThread>> threads() => _told(super.threads());

  @override
  Future<List<BridgeAgent>> agents() => _told(super.agents());

  @override
  Future<List<BridgeProvider>> providers() => _told(super.providers());

  @override
  Future<SessionBackend> open(String root, String id) async {
    sessions[id] = FakeSession(id: id);
    await hook('open');
    return super.open(root, id);
  }

  @override
  Future<void> delete(String root, String id, {required bool worktree}) async {
    await hook('delete');
    machine.threads = [
      for (final thread in machine.threads)
        if (thread.id != id) thread,
    ];
  }
}

class _Alarm(final Duration after, final void Function() ring)
    implements Timer {
  @override
  var isActive = true;

  @override
  int get tick => 0;

  @override
  void cancel() => isActive = false;
}

class _Changes(int seed, final String home) {
  final random = Random(seed);
  final waiting = <Completer<void>>[];
  final alarms = <_Alarm>[];
  final looks = <_Alarm>[];
  final machines = {
    for (final address in _addresses)
      address: _Machine('${address ?? 'mac'}-0'),
  };
  final linked = <String?>{..._addresses};
  final kept = <String>{};
  final log = <String>[];
  var _replaced = 0;
  late final SessionState state;
  late final RustAgentHostLinks links;
  late final OpenTabs tabs;

  late final _zone = Zone.current.fork(
    specification: ZoneSpecification(
      createTimer: (self, parent, zone, after, ring) {
        if (after == .zero) return parent.createTimer(zone, after, ring);
        final alarm = _Alarm(after, () => zone.run(ring));
        alarms.add(alarm);
        return alarm;
      },
      createPeriodicTimer: (self, parent, zone, every, ring) {
        final look = _Alarm(every, () {});
        looks.add(look);
        return look;
      },
    ),
  );

  Future<void> pause() {
    final answer = Completer<void>();
    waiting.add(answer);
    return answer.future;
  }

  Future<HostBackend> _open(String? address) async {
    await pause();
    final machine = machines[address]!;
    if (!machine.up) throw StateError('${machine.id} does not answer');
    return _Link(machine, this);
  }

  Future<void> start() => _zone.run(() async {
    state = SessionState(null);
    links = RustAgentHostLinks(
      state,
      {'META_HARNESS_HOME': home},
      open: _open,
      random: random,
      machineOf: (_) async {
        await pause();
        return 'server';
      },
    );
    tabs = OpenTabs(session: state);
    for (final address in linked) {
      unawaited(links.connect(address));
    }
    await _drain();
    for (final listed in [...state.recent.value]) {
      tabs.openNew();
      unawaited(state.openListed(listed));
      tabs.arrive();
      await _drain();
    }
    keepTabs();
  });

  T _any<T>(List<T> of) => of[random.nextInt(of.length)];

  void _answerAny() =>
      waiting.removeAt(random.nextInt(waiting.length)).complete();

  Future<void> _drain() async {
    await pumpEventQueue();
    while (waiting.isNotEmpty) {
      _answerAny();
      await pumpEventQueue();
    }
  }

  Iterable<_Link> _linksTo(_Machine machine) => [
    for (final address in _addresses)
      if (state.hostOf(address) case final _Link link
          when link.machine == machine)
        link,
  ];

  void step() => _zone.run(() {
    final address = _any(_addresses);
    final machine = machines[address]!;
    final rows = state.recent.value;
    switch (random.nextInt(24)) {
      case < 8 when waiting.isNotEmpty:
        _answerAny();
      case 8 when linked.add(address):
        log.add('link $address');
        unawaited(links.connect(address));
      case 9 when address != null && linked.remove(address):
        log.add('unlink $address');
        kept.clear();
        links.disconnect(address);
      case 10:
        log.add('${machine.up ? 'stop' : 'start'} ${machine.id}');
        machine.up = !machine.up;
      case 11 when address != null:
        final next = _Machine('$address-${++_replaced}');
        log.add('replace ${machine.id} by ${next.id}');
        machine.up = false;
        machines[address] = next;
      case 12:
        final alarm = alarms.where((one) => one.isActive).firstOrNull;
        if (alarm != null) _ring(alarm);
      case 13:
        log.add('new thread and agent on ${machine.id}');
        machine.change();
        for (final link in _linksTo(machine)) {
          link
            ..threadNews.add(event(.threadsChanged, 0))
            ..announceAgentChange();
        }
      case 14 when rows.isNotEmpty:
        final listed = _any(rows);
        log.add('settle ${listed.thread.id}');
        unawaited(state.changeThread(listed, .settle));
      case 15 when rows.isNotEmpty:
        final listed = _any(rows);
        log.add('delete ${listed.thread.id}');
        kept.remove(listed.thread.id);
        unawaited(state.delete(listed, worktree: false));
      case 16 when rows.isNotEmpty:
        final listed = _any(rows);
        if (state.hostOf(listed.address) != listed.host) return;
        log.add('open ${listed.thread.id}');
        tabs.openNew();
        unawaited(state.openListed(listed));
        tabs.arrive();
      case 17:
        log.add('draft on $address');
        tabs.openNew();
        state.newSession(start: (address: address, root: _root));
        tabs.arrive();
      case 18:
        log.add('list');
        unawaited(state.loadThreads());
      case 19:
        log.add('news of the network');
        links.networkChanged();
      case 20:
        log.add('pick ${address == null ? 'no project' : 'a project'}');
        if (state.thread.draft) {
          state.chooseStartRoot(address == null ? null : _root);
        }
      case 21 when linked.contains(address):
        log.add('start on $address');
        if (state.thread.draft) unawaited(links.startOn(address));
      case 22:
        log.add('every connection drops');
        for (final address in _addresses) {
          state.hostOf(address)?.close();
        }
        unawaited(state.loadThreads());
      case 23:
        for (final alarm in alarms.where((one) => one.isActive).toList()) {
          _ring(alarm);
        }
    }
  });

  void _ring(_Alarm alarm) {
    log.add('ring after ${alarm.after.inMilliseconds} ms');
    alarm.isActive = false;
    alarm.ring();
  }

  void keepTabs() {
    for (final tab in tabs.all) {
      if (tab.place case ThreadPlace(:final key?) when tab.seen) {
        kept.add(key.thread);
      }
    }
  }

  Future<void> rest() => _zone.run(() async {
    for (var round = 0; round < 3; round++) {
      await _drain();
      unawaited(state.loadStart());
      await _drain();
      for (final alarm in alarms.where((one) => one.isActive).toList()) {
        _ring(alarm);
      }
      await _drain();
    }
    for (var read = 0; read < 3; read++) {
      for (final machine in machines.values) {
        machine.change();
      }
      unawaited(state.loadStart());
      for (var some = 0; some < 8; some++) {
        await pumpEventQueue(times: 3);
        if (waiting.isNotEmpty) _answerAny();
      }
    }
    await _drain();
  });

  void check() {
    final missing = {
      for (final address in linked)
        if (!machines[address]!.up) address,
    };
    expect({
      for (final address in _addresses)
        if (state.answers(address)) address,
    }, linked.difference(missing));
    expect(
      alarms.where((one) => one.isActive),
      hasLength(missing.length),
      reason: 'one retry for each missing host',
    );
    expect(
      looks.where((one) => one.isActive),
      hasLength(missing.contains(null) ? 1 : 0),
      reason: 'one look for a missing service of this Mac',
    );
    for (final address in linked.difference(missing)) {
      final machine = machines[address]!;
      final host = state.hostOf(address);
      final threads = [
        for (final listed in state.recent.value)
          if (listed.address == address) listed,
      ];
      expect(threads.map((one) => one.host), everyElement(same(host)));
      expect(
        {for (final one in threads) one.thread.id},
        {for (final thread in machine.threads) thread.id},
      );
      expect(
        {
          for (final one in threads)
            if (one.thread.placement.settled) one.thread.id,
        },
        {
          for (final thread in machine.threads)
            if (thread.placement.settled) thread.id,
        },
      );
    }
    expect(
      {for (final hosted in state.agents.list.value) hosted.name},
      {
        for (final address in linked.difference(missing))
          for (final agent in machines[address]!.agents) agent.name,
      },
    );
    for (final hosted in state.agents.list.value) {
      expect(hosted.host, same(state.hostOf(hosted.address)));
    }
    final open = {
      for (final tab in tabs.all)
        if (tab.place case ThreadPlace(:final key?)) key.thread,
    };
    expect(open, containsAll(kept), reason: 'the tabs of threads that exist');
    final thread = state.thread;
    if (thread.viewHost case final _Link view) {
      expect(
        thread.providers.value.single.name,
        view.machine.providers.single.name,
      );
      if (thread.draft) {
        expect(thread.model.value?.instance, view.machine.id);
      }
    }
    expect([
      for (final notice in state.notices.value)
        if (notice.text.contains('Could not read the threads')) notice.text,
    ], isEmpty);
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  for (var first = 0; first < 60; first += 10) {
    test('Whatever order hosts join, stall, fail and return in, at rest Liquid '
        'shows what they hold, orders $first to ${first + 9}', () async {
      final home = Directory.systemTemp.createTempSync('liquid-hosts-');
      addTearDown(() => home.deleteSync(recursive: true));
      for (var seed = first; seed < first + 10; seed++) {
        final changes = _Changes(seed, home.path);
        try {
          await changes.start();
          for (var round = 0; round < 4; round++) {
            for (var step = 0; step < 40; step++) {
              changes.step();
              await pumpEventQueue(times: 3);
            }
            await changes.rest();
            changes.check();
            changes.keepTabs();
          }
        } on Object {
          printOnFailure('seed $seed:\n${changes.log.join('\n')}');
          rethrow;
        }
        changes.tabs.dispose();
      }
    });
  }
}
