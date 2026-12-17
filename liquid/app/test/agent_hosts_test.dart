import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/app.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/rust/api/hosts.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'fake_host.dart';

const remote = 'ws://studio.local:3774';
const client = 'liquid-studio-s-mac';
const mini = SavedAgentHost(
  name: 'Studio mini',
  address: remote,
  client: client,
);
const miniActive = SavedAgentHost(
  name: 'Studio mini',
  address: remote,
  client: client,
  active: true,
);

class FakeAgentHosts implements AgentHostBridge {
  final reaches = <String?, BridgeReach>{};
  final calls = <String>[];
  Object? pairError;
  Object? forgetError;

  @override
  Future<BridgePairing> pair(String address, String code) async {
    calls.add('pair $address $code');
    if (pairError case final error?) throw error;
    return BridgePairing(
      host: address == remote ? 'Studio mini' : 'Lab',
      client: client,
    );
  }

  @override
  Future<void> forget(String address) async {
    calls.add('forget $address');
    if (forgetError case final error?) throw error;
  }

  @override
  Future<BridgeReach> reach(String? address) async {
    calls.add('reach ${address ?? 'local'}');
    return reaches[address] ?? BridgeReach.offline;
  }
}

class FakeLinks implements AgentHostLinks {
  FakeLinks(this.started, {this.startFailure, this.starting});

  final List<String?> started;
  final String? startFailure;

  final Future<String?> Function(String? address)? starting;

  @override
  Future<void> connect(String? address) async {}

  @override
  void disconnect(String address) {}

  @override
  Future<String?> startOn(String? address) async {
    started.add(address);
    if (starting case final starting?) return starting(address);
    return startFailure;
  }
}

class _UnreachableLinks extends FakeLinks {
  _UnreachableLinks(super.started);

  @override
  Future<void> connect(String? address) async =>
      throw const FileSystemException('no answer');
}

void main() {
  late FakeAgentHosts bridge;
  late List<AgentHostsSettings> saved;
  late List<String?> switched;

  AgentHostsController controller({
    AgentHostsSettings settings = const AgentHostsSettings(),
    String? switchFailure,
    Future<String?> Function(String? address)? starting,
    Future<void> Function(AgentHostsSettings next)? save,
  }) => AgentHostsController(
    settings: settings,
    bridge: bridge,
    save: save ?? (next) async => saved.add(next),
    links: FakeLinks(switched, startFailure: switchFailure, starting: starting),
  );

  setUp(() {
    bridge = FakeAgentHosts()
      ..reaches[null] = BridgeReach.connected
      ..reaches[remote] = BridgeReach.connected;
    saved = [];
    switched = [];
  });

  Future<void> openAgentHosts(WidgetTester tester) async {
    await tester.sendKeyDownEvent(
      LogicalKeyboardKey.metaLeft,
      platform: 'macos',
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.comma, platform: 'macos');
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft, platform: 'macos');
    await tester.pumpAndSettle();
    await tap(tester, find.text('Agent hosts').first);
  }

  Future<void> show(WidgetTester tester, AgentHostsController hosts) async {
    await tester.binding.setSurfaceSize(const Size(1600, 1000));
    final shortcuts = await ShortcutController.load(
      MemoryStore(ShortcutSettings.standard()),
      FakeHost(),
    );
    final state = SessionState(FakeAgentHost());
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(
      tester,
      AgentShell(state: state, shortcuts: shortcuts, agentHosts: hosts),
    );
    await openAgentHosts(tester);
  }

  Future<void> pumpSessions(WidgetTester tester, SessionState state) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    await tester.pumpWidget(LiquidApp(launch: ValueNotifier(Launch(state))));
    await tester.pumpAndSettle();
  }

  Future<void> chooseInRow(
    WidgetTester tester,
    String? address,
    String item,
  ) async {
    await tap(
      tester,
      find.descendant(
        of: find.byKey(ValueKey<String?>(address)),
        matching: find.byTooltip('More actions'),
      ),
    );
    await tap(tester, find.text(item));
  }

  Finder usedFor(String? address) => find.descendant(
    of: find.byKey(ValueKey<String?>(address)),
    matching: find.text('Used for threads'),
  );

  test(
    'keeps the saved hosts, one active at most, and reads back what it wrote',
    () {
      final settings = AgentHostsSettings([
        const SavedAgentHost(
          name: 'Studio mini',
          address: remote,
          client: client,
          active: true,
        ),
        const SavedAgentHost(
          name: 'Lab',
          address: 'ws://lab:3774',
          client: client,
        ),
      ]);
      final lab = settings.withActive('ws://lab:3774');
      expect(
        AgentHostsSettings.fromJson(settings.toJson()).activeAddress,
        remote,
      );
      expect(lab.activeAddress, 'ws://lab:3774');
      expect(lab.hosts.where((host) => host.active), hasLength(1));
      expect(settings.withActive(null).activeAddress, isNull);
      expect(settings.without(remote).activeAddress, isNull);
      expect(
        AgentHostsSettings.fromJson({
          'hosts': [
            {'name': 'no address'},
            3,
            {'name': 'Lab', 'address': 'ws://lab:3774', 'client': client},
          ],
        }).hosts.map((host) => host.address),
        ['ws://lab:3774'],
        reason: 'malformed entries are dropped',
      );
      expect(AgentHostsSettings.fromJson({'hosts': 'x'}).hosts, isEmpty);
    },
  );

  testWidgets('adds a host from its address and pairing code, names the '
      'dialog fields, and says when nothing changed', (tester) async {
    final semantics = tester.ensureSemantics();
    bridge.pairError = AnyhowException(
      'That pairing code is wrong, already used or expired.',
    );
    await show(tester, controller());
    await tap(tester, find.widgetWithText(GhostButton, 'Add agent host'));

    expect(
      tester.getSemantics(find.bySemanticsLabel(RegExp('^Host'))),
      matchesSemantics(
        isTextField: true,
        isFocused: true,
        isFocusable: true,
        hasEnabledState: true,
        isEnabled: true,
        hasFocusAction: true,
        hasTapAction: true,
        hasSetTextAction: true,
        hasSetSelectionAction: true,
      ),
    );
    expect(
      tester.getSemantics(find.bySemanticsLabel(RegExp('^Pairing code'))),
      matchesSemantics(
        isTextField: true,
        isFocusable: true,
        hasEnabledState: true,
        isEnabled: true,
        hasFocusAction: true,
        hasTapAction: true,
      ),
    );

    await tester.enterText(
      find
          .descendant(of: find.byType(Dialog), matching: find.byType(TextField))
          .at(0),
      remote,
    );
    await tester.enterText(
      find
          .descendant(of: find.byType(Dialog), matching: find.byType(TextField))
          .at(1),
      'AAAA-AAAA',
    );
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expectOne(
      find.text(
        'Could not add the agent host; nothing changed in Liquid. That pairing code is wrong, already used or expired.',
      ),
    );
    expect(saved, isEmpty);

    bridge.pairError = null;
    await tap(tester, find.widgetWithText(PrimaryButton, 'Add agent host'));

    expectNone(find.widgetWithText(PrimaryButton, 'Add agent host'));
    expectOne(find.text('Studio mini'));
    expect(bridge.calls, contains('pair $remote AAAA-AAAA'));
    expect(saved.single.activeAddress, isNull);
    expect(saved.single.hosts.single.address, remote);
    expect(saved.single.hosts.single.client, client);
    semantics.dispose();
  });

  testWidgets('a host that cannot start sessions is not used, and the saved '
      'choice goes back', (tester) async {
    await show(
      tester,
      controller(
        settings: AgentHostsSettings([mini]),
        switchFailure:
            'Liquid could not connect to the agent host $remote: no answer.',
      ),
    );

    await chooseInRow(tester, remote, 'Use for threads');

    expectOne(
      find.text(
        'Could not use Studio mini for threads; nothing changed. Liquid could not connect to the agent host $remote: no answer.',
      ),
    );
    expect(saved.map((next) => next.activeAddress), [remote, null]);
  });

  testWidgets('an agent on another host that names itself updates the sidebar '
      'while a thread on this Mac is open', (tester) async {
    final state = SessionState(
      FakeAgentHost()..threadList = [threadOf('local', title: 'Local session')],
    );
    final studio = FakeAgentHost()
      ..hostName = 'Studio mini'
      ..agentList = [agentOf('news-bot', named: false, thread: 'studio')];
    await state.addHost(remote, studio);
    await state.openThread('local', root: acmeRoot);
    await pumpSessions(tester, state);
    expectOne(find.text('New agent'));

    studio.agentList = [agentOf('news-bot', title: 'Avalon', thread: 'studio')];
    studio.announceAgentChange();
    await tester.pumpAndSettle();

    expectNone(find.text('New agent'));
    expectOne(find.text('Avalon'));
  });

  testWidgets('the sidebar lists each agent host’s sessions, marks a remote '
      'one, and opens it on its host', (tester) async {
    final state = SessionState(
      FakeAgentHost()..threadList = [threadOf('local', title: 'Local session')],
    );
    final studio = FakeAgentHost()
      ..hostName = 'Studio mini'
      ..threadList = [threadOf('studio', title: 'Studio session')];
    await state.addHost(remote, studio, machine: 'mac-mini');
    await pumpSessions(tester, state);

    expectOne(find.text('Local session'));
    expectOne(find.text('Studio session'));
    expectOne(
      find.descendant(
        of: find.byKey(const Key('session-studio')),
        matching: find.byTooltip('Studio mini'),
      ),
    );
    expectOne(
      find.descendant(
        of: find.byKey(const Key('session-studio')),
        matching: find.text('Studio mini'),
      ),
    );
    expectOne(
      find.descendant(
        of: find.byKey(const Key('session-local')),
        matching: find.text('This Mac'),
      ),
    );

    await tap(tester, find.byKey(const Key('session-studio')));

    expect(studio.calls, ['open studio']);
    expect(state.thread.address, remote);
  });

  testWidgets('an open session whose agent host stops answering says so in '
      'the composer after 2 s, until it answers', (tester) async {
    final session = FakeSession(id: 'studio');
    final studio = FakeAgentHost(session: session)
      ..hostName = 'Studio mini'
      ..threadList = [threadOf('studio', title: 'Studio session')];
    final state = SessionState(FakeAgentHost());
    await state.addHost(remote, studio);
    await state.openThread('studio', address: remote, root: acmeRoot);
    await pumpSessions(tester, state);

    session.fail('the host is down');
    await tester.pump(const Duration(seconds: 1));
    expect(
      find.textContaining('is reconnecting'),
      findsNothing,
      reason: 'T3 waits 2 s before it says so',
    );
    await tester.pump(const Duration(seconds: 1));
    expectOne(
      find.text(
        'Studio mini is reconnecting. Liquid could not connect to the agent host $remote: the host is down.',
      ),
    );
    expect(state.thread.session, same(session), reason: 'the Chat stays open');

    await state.addHost(remote, FakeAgentHost(session: session));
    await tester.pump();
    expectNone(find.textContaining('is reconnecting'));
  });

  testWidgets(
    'removes a host from this device after confirmation, forgets its token, and shows This Mac at once when it was in use',
    (tester) async {
      await show(
        tester,
        controller(settings: const AgentHostsSettings([miniActive])),
      );

      await chooseInRow(tester, remote, 'Remove from this device…');
      expectOne(find.text('Remove Studio mini from this device?'));
      expectOne(find.textContaining('meta host revoke liquid-studio-s-mac'));
      await tap(tester, find.text('Cancel'));
      expect(bridge.calls, isNot(contains('forget $remote')));

      await chooseInRow(tester, remote, 'Remove from this device…');
      await tap(tester, find.widgetWithText(DangerButton, 'Remove host'));

      expect(bridge.calls, contains('forget $remote'));
      expectNone(find.text('Studio mini'));
      expect(saved.last.hosts, isEmpty);
      expect(switched, [null]);
      expect(saved.last.activeAddress, isNull);
      expectOne(usedFor(null));
    },
  );

  test('a host that cannot connect after it is saved leaves the list and its token is forgotten', () async {
    final hosts = AgentHostsController(
      settings: const AgentHostsSettings(),
      bridge: bridge,
      save: (next) async => saved.add(next),
      links: _UnreachableLinks(switched),
    );

    await expectLater(
      hosts.pair(remote, 'AAAA-AAAA'),
      throwsA(isA<AgentHostsError>()),
    );
    expect(hosts.value.hosts, isEmpty);
    expect(saved.last.hosts, isEmpty);
    expect(bridge.calls.last, 'forget $remote');
  });
}
