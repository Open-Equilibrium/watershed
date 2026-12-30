import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/browser.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/scheduled_tasks.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/terminal.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/backend.dart';

class _Host(final List<Symbol> reached) implements AgentHost {
  late final session = _Session(reached);
  final lists = <int, StreamController<BridgeScheduledTasks>>{};
  final stopped = <int>[];

  @override
  Stream<BridgeScheduledTasks> scheduledTasks({required int reading}) =>
      (lists[reading] = StreamController()).stream;

  @override
  Future<void> scheduledTasksStop({required int reading}) async =>
      stopped.add(reading);

  @override
  void dispose() => isDisposed = true;

  @override
  var isDisposed = false;

  @override
  Future<AgentProject> project({required String root}) async => _Project(this);

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      reached.add(invocation.memberName);
}

class _Project(final _Host _host) implements AgentProject {
  @override
  Future<AgentSession> open({required String id}) async => _host.session;

  @override
  Future<GitCheckout> git() async => _Checkout(_host.reached);

  @override
  void dispose() {}

  @override
  dynamic noSuchMethod(Invocation invocation) => _host.noSuchMethod(invocation);
}

class _Checkout(final List<Symbol> reached) implements GitCheckout {
  @override
  void dispose() {}

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      reached.add(invocation.memberName);
}

class _Session(final List<Symbol> reached) implements AgentSession {
  final _tabs = StreamController<List<BridgeServerBrowserTab>>();
  final readings = <int>[];
  final stopped = <int>[];
  var stops = 0;
  var _disposed = false;

  Stream<T> _open<T>() => StreamController<T>().stream;

  Future<void> _stop() async {
    if (_disposed) {
      throw StateError('Try to use RustArc after it has been disposed');
    }
    stops++;
  }

  @override
  Future<String> id() async => 'thread-1';

  @override
  Stream<List<BridgeServerBrowserTab>> browserTabsEvents() => _tabs.stream;

  @override
  Future<void> browserTabsStop() => _stop();

  @override
  Stream<BridgeEvent> events({required int id}) => _open();

  @override
  Future<void> eventsStop() => _stop();

  @override
  Stream<List<BridgeLocalServer>> serversEvents() => _open();

  @override
  Future<void> serversStop() => _stop();

  @override
  Stream<List<BridgeAutomation>> automations({required int reading}) {
    readings.add(reading);
    return _open();
  }

  @override
  Future<void> automationsStop({required int reading}) {
    stopped.add(reading);
    return _stop();
  }

  @override
  Stream<Lineage> lineageEvents() => _open();

  @override
  Future<void> lineageStop() => _stop();

  @override
  Stream<BridgeTerminalEvent> terminalEvents({
    required String terminal,
    required int cols,
    required int rows,
  }) => _open();

  @override
  Future<void> terminalStop({required String terminal}) => _stop();

  @override
  Stream<BridgeBrowserViewItem> browserView({
    required String connection,
    required String tab,
    required int width,
    required int height,
  }) => _open();

  @override
  Future<void> browserViewStop({required String connection}) => _stop();

  @override
  void dispose() => _disposed = true;

  @override
  bool get isDisposed => _disposed;

  @override
  Future<GitCheckout> git() async => _Checkout(reached);

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      reached.add(invocation.memberName);
}

void main() {
  late _Host rust;
  late HostBackend host;
  late _Session session;
  late SessionBackend backend;

  setUp(() async {
    rust = _Host([]);
    host = HostBackend(rust);
    session = rust.session;
    backend = await host.open('/work', 'thread-1');
  });

  test('cancelling a browser-tabs stream stops the session stream', () async {
    final subscription = backend.browserTabChanges().listen((_) {});
    await subscription.cancel();
    expect(session.stops, 1);
  });

  test('cancelling any session stream after its session was closed does not '
      'stop the disposed session', () async {
    final subscriptions = [
      backend.events(1).listen((_) {}),
      backend.serverChanges().listen((_) {}),
      backend.browserTabChanges().listen((_) {}),
      backend.automations().listen((_) {}),
      backend.lineageChanges().listen((_) {}),
      backend.terminalEvents('terminal', cols: 80, rows: 24).listen((_) {}),
      backend
          .browserView('connection', 'tab', width: 1, height: 1)
          .listen((_) {}),
    ];
    backend.close();
    await Future.wait([
      for (final subscription in subscriptions) subscription.cancel(),
    ]);
    expect(session.stops, 0);
  });

  test('each reading of the scheduled tasks has a higher number and is stopped '
      'by it', () async {
    final readings = [
      for (final read in [
        backend.automations,
        backend.automations,
        host.scheduledTasks,
        host.scheduledTasks,
      ])
        read().listen((_) {}),
    ];
    final numbers = [...session.readings, ...rust.lists.keys];
    expect(numbers, hasLength(4));
    expect(numbers, orderedEquals({...numbers}.toList()..sort()));
    await readings[0].cancel();
    await readings[2].cancel();
    expect(session.stopped, [numbers[0]]);
    expect(rust.stopped, [numbers[2]]);
    rust.dispose();
    await readings[3].cancel();
    expect(rust.stopped, hasLength(1));
  });

  test('a list of scheduled tasks that cannot be started says so', () async {
    host.close();
    await expectLater(
      host.scheduledTasks(),
      emitsInOrder([emitsError(isStateError), emitsDone]),
    );
  });

  for (final name in ['thread', 'agent host']) {
    test('once the $name is closed, every handle opened from it refuses and '
        'nothing reaches the agent host', () async {
      final threadGit = backend.git();
      final projectGit = host.git('/work');
      final byThread = <Future<void> Function()>[
        () => backend.respond('r1', 'accept'),
        () => backend.stop(),
        () async => backend.automations(),
        () => threadGit.publish('github', 'acme/api', public: true),
      ];
      final byHost = <Future<void> Function()>[
        () => host.agentUpdate('scribe', rename: 'Bob'),
        () => host.delete('/work', 'thread-1', worktree: true),
        () => projectGit.switchTo('main'),
      ];
      name == 'thread' ? backend.close() : host.close();
      for (final call in [...byThread, if (name != 'thread') ...byHost]) {
        await expectLater(Future(call), throwsStateError);
      }
      expect(rust.reached, isEmpty);
    });
  }

  test('every handle of an agent host is held behind a Live, so a new action '
      'cannot miss the refusal', () {
    final handle = RegExp(
      r'\b(AgentHost|AgentProject|AgentSession|GitCheckout)\b(?!\.connect)',
    );
    final declared = RegExp(
      r'^(?:  |.*\bclass [^(]*\()(?:required )?((?:late )?(?:final|var) .*)',
    );
    final held = [
      for (final file in Directory('lib').listSync(recursive: true))
        if (file is File &&
            file.path.endsWith('.dart') &&
            !file.path.startsWith('lib/src/rust/'))
          for (final line in file.readAsLinesSync())
            if (handle.hasMatch(line) &&
                (!file.path.endsWith('session/backend.dart') ||
                    declared.hasMatch(line)))
              declared.firstMatch(line)?.group(1) ?? line.trim(),
    ];
    expect(held, hasLength(3));
    expect(held, everyElement(startsWith('final Live<')));
  });
}
