import 'dart:async';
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
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/rust/api/hosts.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'fake_host.dart';
import 'fake_workspace.dart';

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
    await state.open('thread-1', root: acmeRoot);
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

  testWidgets('lists This Mac first, marks the host in use, and checks the '
      'hosts every 10 s and on resume', (tester) async {
    bridge.reaches[remote] = BridgeReach.offline;
    await show(
      tester,
      controller(settings: const AgentHostsSettings([miniActive])),
    );

    expectOne(find.text('This Mac'));
    expect(
      tester.getTopLeft(find.text('This Mac')).dy,
      lessThan(tester.getTopLeft(find.text('Studio mini')).dy),
    );
    expectOne(find.text('Connected'));
    expectOne(find.text('$remote · Offline'));
    expectOne(find.text('Used for threads'));
    expect(bridge.calls, containsAll(['reach local', 'reach $remote']));

    int checks(String? address) => bridge.calls
        .where((call) => call == 'reach ${address ?? 'local'}')
        .length;
    expect(checks(null), 1);

    await tester.pump(const Duration(seconds: 10));
    expect(checks(null), 2);
    expect(checks(remote), 2);

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pump();
    expect(checks(null), 3);
    expect(checks(remote), 3);
  });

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
    expect(state.sessionAddress, remote);
  });

  testWidgets('an open session whose agent host stops answering says so in '
      'the composer after 2 s, until it answers', (tester) async {
    final session = FakeSession(id: 'studio');
    final studio = FakeAgentHost(session: session)
      ..hostName = 'Studio mini'
      ..threadList = [threadOf('studio', title: 'Studio session')];
    final state = SessionState(FakeAgentHost());
    await state.addHost(remote, studio);
    await state.open('studio', address: remote, root: acmeRoot);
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
    expect(state.session, same(session), reason: 'the Chat stays open');

    await state.addHost(remote, FakeAgentHost(session: session));
    await tester.pump();
    expectNone(find.textContaining('is reconnecting'));
  });

  testWidgets('a failing agent host at start is said in Settings and the '
      'Workspace, and This Mac can be chosen', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1600, 1000));
    final shortcuts = await ShortcutController.load(
      MemoryStore(ShortcutSettings.standard()),
      FakeHost(),
    );
    await tester.pumpWidget(
      LiquidApp(
        launch: ValueNotifier(
          Launch(
            SessionState(null),
            problem: 'Liquid could not connect to the agent host ws://studio.local:3774: no answer.',
          ),
        ),
        shortcuts: shortcuts,
        agentHosts: controller(
          settings: const AgentHostsSettings([miniActive]),
        ),
      ),
    );
    await tester.pumpAndSettle();

    await openAgentHosts(tester);
    await chooseInRow(tester, null, 'Use for threads');

    expect(switched, [null]);
    expectOne(usedFor(null));

    final workspace = WorkspaceState(FakeWorkspace());
    await workspace.start(show: true);
    await tester.pumpWidget(
      LiquidApp(
        launch: ValueNotifier(
          Launch(
            SessionState(null),
            problem: 'Liquid could not connect to the agent host ws://studio.local:3774: no answer.',
          ),
        ),
        workspace: workspace,
      ),
    );
    await tester.pumpAndSettle();
    expectOne(
      find.text(
        'Liquid could not connect to the agent host ws://studio.local:3774: no answer.',
      ),
    );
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

  testWidgets('removing the host in use saves the list before This Mac is '
      'shown', (tester) async {
    await show(
      tester,
      controller(
        settings: const AgentHostsSettings([miniActive]),
        save: (next) async {
          if (next.hosts.isEmpty) {
            throw const FileSystemException('disk full');
          }
          saved.add(next);
        },
      ),
    );

    await chooseInRow(tester, remote, 'Remove from this device…');
    await tap(tester, find.widgetWithText(DangerButton, 'Remove host'));

    expect(switched, isEmpty, reason: 'the list is saved first');
    expectOne(
      find.text(
        'Could not remove Studio mini from the list; its token here is forgotten, so remove it again to finish. disk full.',
      ),
    );
  });

  test('a superseded choice never replaces the later one, whether it connects or fails', () async {
    for (final failure in <String?>[null, 'no answer']) {
      final opening = Completer<String?>();
      final hosts = controller(
        settings: AgentHostsSettings([mini]),
        starting: (address) =>
            address == remote ? opening.future : Future.value(null),
      );

      final first = hosts.use(remote);
      await hosts.use(null);
      opening.complete(failure);
      await first;
      await pumpEventQueue();

      expect(
        hosts.value.activeAddress,
        isNull,
        reason: 'the later choice stays',
      );
      expect(saved.last.activeAddress, isNull);
    }
  });

  test('a delayed save never publishes over a later choice', () async {
    final gate = Completer<void>();
    var saves = 0;
    final hosts = controller(
      settings: AgentHostsSettings([mini]),
      save: (next) async {
        if (saves++ == 0) await gate.future;
        saved.add(next);
      },
    );

    final choosing = hosts.use(remote);
    await pumpEventQueue();
    final choosingNone = hosts.use(null);
    gate.complete();
    await choosing;
    await choosingNone;

    expect(hosts.value.activeAddress, isNull);
    expect(saved.last.activeAddress, isNull);
    expect(switched, [null], reason: 'the superseded choice never starts');
  });

  test(
    'a pairing that waits for a save keeps the host it did not wait for',
    () async {
      final gate = Completer<void>();
      var saves = 0;
      final hosts = controller(
        save: (next) async {
          if (saves++ == 0) await gate.future;
          saved.add(next);
        },
      );
      const lab = 'ws://lab:3774';

      final first = hosts.pair(remote, 'AAAA-AAAA');
      await pumpEventQueue();
      final second = hosts.pair(lab, 'BBBB-BBBB');
      gate.complete();
      await first;
      await second;

      expect(hosts.value.hosts.map((host) => host.address), [remote, lab]);
      expect(saved.last.hosts.map((host) => host.address), [remote, lab]);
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

  test('a failed switch keeps a host paired while it was running', () async {
    final opening = Completer<String?>();
    final hosts = controller(
      settings: AgentHostsSettings([mini]),
      starting: (_) => opening.future,
    );
    const lab = 'ws://lab:3774';

    final choosing = hosts.use(remote);
    await pumpEventQueue();
    await hosts.pair(lab, 'BBBB-BBBB');
    opening.complete('no answer');

    await expectLater(choosing, throwsA(isA<AgentHostsError>()));
    expect(hosts.value.hosts.map((host) => host.address), [remote, lab]);
    expect(hosts.value.activeAddress, isNull);
    expect(saved.last.hosts.map((host) => host.address), [remote, lab]);
  });

  test('a host whose list cannot be saved is forgotten again, and a failed forget is said', () async {
    final hosts = controller(
      save: (_) async => throw const FileSystemException('disk full'),
    );

    await expectLater(
      hosts.pair(remote, 'AAAA-AAAA'),
      throwsA(
        isA<AgentHostsError>().having(
          (error) => error.message,
          'message',
          'Could not add the agent host. Studio mini keeps this device paired as liquid-studio-s-mac; run meta host revoke liquid-studio-s-mac there to remove it. disk full.',
        ),
      ),
    );
    expect(bridge.calls.last, 'forget $remote');
    expect(hosts.value.hosts, isEmpty);

    bridge.forgetError = Exception('locked');
    await expectLater(
      hosts.pair(remote, 'BBBB-BBBB'),
      throwsA(
        isA<AgentHostsError>().having(
          (error) => error.message,
          'message',
          startsWith(
            'Could not add the agent host. Studio mini keeps this device paired as liquid-studio-s-mac; run meta host revoke liquid-studio-s-mac there to remove it. Its device token could not be forgotten',
          ),
        ),
      ),
    );
  });
}
