import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/app.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/entry_switch.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/hosts.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/workspaces.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'fake_host.dart';

const remote = 'ws://studio.local:3774';
const client = 'liquid-studio-s-mac';
const hiring = BridgeFollows(workspace: 'Workspace', name: 'Hiring team');
const studio = BridgeFollows(
  workspace: 'Workspace-00000000000000000000000000000001',
  name: 'Studio North',
);
const mini = SavedAgentHost(
  name: 'Studio mini',
  address: remote,
  client: client,
  follows: hiring,
);
const miniActive = SavedAgentHost(
  name: 'Studio mini',
  address: remote,
  client: client,
  active: true,
  follows: hiring,
);

class FakeAgentHosts() implements AgentHostBridge {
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
    return reaches[address] ?? .offline;
  }
}

class FakeLinks(
  final List<String?> started, {
  final String? startFailure,
  final Future<String?> Function(String? address)? starting,
  Map<String?, BridgeFollows>? hostFollows,
  List<(String?, BridgeFollows)>? followed,
  final Future<void> Function()? reading,
}) implements AgentHostLinks {
  this : hostFollows = hostFollows ?? {}, followed = followed ?? [];

  final Map<String?, BridgeFollows> hostFollows;

  final List<(String?, BridgeFollows)> followed;

  @override
  Future<BridgeFollows?> follows(String? address, {String? environment}) async {
    final reported = hostFollows[address];
    await reading?.call();
    return reported;
  }

  @override
  String? environmentOf(String? address) => environments[address];

  final environments = <String?, String>{};

  void _reached(String? address, String? environment) {
    if (environment != null && environment != environmentOf(address)) {
      throw StateError('another host');
    }
  }

  @override
  Future<void> follow(
    String? address,
    BridgeFollows follows, {
    String? environment,
  }) async {
    _reached(address, environment);
    followed.add((address, follows));
    hostFollows[address] = follows;
  }

  final versionChecks = <String?, bool>{};
  Object? versionCheckError;

  @override
  Future<List<BridgeServerTools>> serverTools(
    String? address, {
    String? environment,
  }) async => const [];

  @override
  Future<BridgeServerTools> lookUpTools(
    String? address,
    String server, {
    String? environment,
  }) => throw UnimplementedError();

  @override
  Future<BridgeVersions> versions(
    String? address, {
    String? environment,
  }) async => BridgeVersions(
    check: versionChecks[address] ?? (throw StateError('no answer')),
    servers: const [],
  );

  @override
  Future<void> setVersionCheck(
    String? address, {
    required bool on,
    String? environment,
  }) async {
    _reached(address, environment);
    if (versionCheckError case final error?) throw error;
    versionChecks[address] = on;
  }

  @override
  Future<List<String>> fixVersion(
    String? address,
    String server, {
    String? environment,
  }) => throw UnimplementedError();

  @override
  Future<BridgeFollowedSets> sets(String? address, {String? environment}) =>
      throw UnimplementedError();

  @override
  Future<Map<String, int>> setThreads(String? address, {String? environment}) =>
      throw UnimplementedError();

  final reachable = <String?>{};

  @override
  final ValueNotifier<int> connections = ValueNotifier(0);

  @override
  bool online(String? address) => reachable.contains(address);

  void reach(String? address) {
    reachable.add(address);
    connections.value++;
  }

  @override
  Future<BridgeApplyReport> apply(
    String? address,
    BridgeFollows follows,
    BridgeCapabilities desired,
    List<BridgeBlock> overwrite,
    List<BridgeBlock> leave, {
    String? environment,
  }) async => const BridgeApplyReport(blocks: [], values: []);

  @override
  Future<BridgeApplyReport> compare(
    String? address,
    String workspace,
    BridgeCapabilities desired, {
    String? environment,
  }) async => const BridgeApplyReport(blocks: [], values: []);

  @override
  Future<BridgeGitHubStatus> githubStatus(String? address) async =>
      const BridgeGitHubStatus(state: .signedIn, login: 'akim');

  @override
  Future<BridgeCapabilities> current(
    String? address, {
    String? environment,
  }) async =>
      const BridgeCapabilities(instructions: [], skills: [], mcpServers: []);

  @override
  Future<BridgeCheck> check(
    String? address,
    String file,
    String text, {
    required bool mcpServer,
    String? environment,
  }) => throw UnimplementedError();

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

class _UnreachableLinks(super.started) extends FakeLinks {
  @override
  Future<void> connect(String? address) async =>
      throw const FileSystemException('no answer');
}

void main() {
  late FakeAgentHosts bridge;
  late List<AgentHostsSettings> saved;
  late List<String?> switched;
  late Map<String?, BridgeFollows> hostFollows;
  late List<(String?, BridgeFollows)> followed;
  Future<void> Function()? reading;

  AgentHostsController controller({
    AgentHostsSettings settings = const AgentHostsSettings(),
    String? switchFailure,
    Future<String?> Function(String? address)? starting,
    Future<void> Function(AgentHostsSettings next)? save,
  }) => AgentHostsController(
    settings: settings,
    bridge: bridge,
    save: save ?? (next) async => saved.add(next),
    links: FakeLinks(
      switched,
      startFailure: switchFailure,
      starting: starting,
      hostFollows: hostFollows,
      followed: followed,
      reading: reading,
    ),
    workspaces: () => (all: const [hiring, studio], current: hiring),
  );

  setUp(() {
    bridge = FakeAgentHosts()
      ..reaches[null] = .connected
      ..reaches[remote] = .connected;
    saved = [];
    switched = [];
    hostFollows = {null: studio, remote: hiring};
    followed = [];
    reading = null;
  });

  Future<void> openAgentHosts(WidgetTester tester) async {
    await tester.sendKeyDownEvent(.metaLeft, platform: 'macos');
    await tester.sendKeyEvent(.comma, platform: 'macos');
    await tester.sendKeyUpEvent(.metaLeft, platform: 'macos');
    await tester.pumpAndSettle();
    await tap(tester, find.text('Agent hosts').first);
  }

  Future<void> show(WidgetTester tester, AgentHostsController hosts) async {
    await tester.binding.setSurfaceSize(const Size(1600, 1000));
    final shortcuts = await ShortcutController.load(
      MemoryStore(.standard()),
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

  test('pinned agent hosts come first, are kept, and go with the host', () {
    const lab = SavedAgentHost(
      name: 'Lab',
      address: 'ws://lab:3774',
      client: client,
    );
    final pinned = const AgentHostsSettings([mini, lab])
        .withPin(lab.address, pinned: true);
    final read = AgentHostsSettings.fromJson(pinned.toJson());
    expect(pinnedFirst([null, remote, lab.address], read.pinned), [
      lab.address,
      null,
      remote,
    ]);
    expect(read.withPin(null, pinned: true).pinned, {null, lab.address});
    expect(read.withPin(lab.address, pinned: false).pinned, isEmpty);
    expect(read.without(lab.address).pinned, isEmpty);
  });

  testWidgets('a pinned agent host moves to the top of the list and back', (
    tester,
  ) async {
    await show(tester, controller(settings: const AgentHostsSettings([mini])));
    double top(String? address) =>
        tester.getTopLeft(find.byKey(ValueKey<String?>(address))).dy;
    Finder pin(String? address, String name) => find.descendant(
      of: find.byKey(ValueKey<String?>(address)),
      matching: find.byTooltip(name),
    );

    expect(top(null), lessThan(top(remote)));
    expectNone(find.text('Pinned'));
    await tap(tester, pin(remote, 'Pin'));
    expect(saved.last.pinned, {remote});
    expect(top(remote), lessThan(top(null)));
    expect(
      tester.getTopLeft(find.text('Pinned')).dy,
      lessThan(tester.getTopLeft(find.text('Other agent hosts')).dy),
    );
    await tap(tester, pin(remote, 'Unpin'));
    expect(saved.last.pinned, isEmpty);
    expect(top(null), lessThan(top(remote)));
  });

  testWidgets('a pin that was not saved says so and moves nothing', (
    tester,
  ) async {
    await show(
      tester,
      controller(
        settings: const AgentHostsSettings([mini]),
        save: (_) async => throw const FileSystemException('disk full'),
      ),
    );
    await chooseInRow(tester, remote, 'Pin');
    expectOne(find.textContaining('Could not pin Studio mini: '));
    expectNone(find.text('Pinned'));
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
    await tester.testTextInput.receiveAction(.done);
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
      workspaces: () => (all: const [hiring], current: hiring),
    );

    await expectLater(
      hosts.pair(remote, 'AAAA-AAAA'),
      throwsA(isA<AgentHostsError>()),
    );
    expect(hosts.value.hosts, isEmpty);
    expect(saved.last.hosts, isEmpty);
    expect(bridge.calls.last, 'forget $remote');
  });

  Finder inMenu(String text) =>
      find.descendant(of: find.byType(Menu), matching: find.text(text));

  Finder follows(String? address) => find.descendant(
    of: find.byKey(ValueKey<String?>(address)),
    matching: find.byKey(const Key('follows')),
  );

  testWidgets('the Follows menu lists this device’s Workspaces with a check on '
      'the followed one, and a change asks first', (tester) async {
    final semantics = tester.ensureSemantics();
    await show(tester, controller(settings: const AgentHostsSettings([mini])));

    expectOne(find.bySemanticsLabel('Studio mini follows Hiring team'));
    expectOne(find.bySemanticsLabel('This Mac follows Studio North'));
    await tap(tester, follows(remote));
    expectOne(find.text('Follow the Capabilities of'));
    expect(
      find.descendant(
        of: find
            .ancestor(
              of: find.byIcon(LucideIcons.check),
              matching: find.byType(Row),
            )
            .first,
        matching: find.text('Hiring team'),
      ),
      findsOneWidget,
    );

    await tap(tester, inMenu('Studio North'));
    expectOne(find.text('Make Studio mini follow Studio North?'));
    expectOne(
      find.text(
        'Studio mini gets Studio North’s instructions, skills and MCP servers in place of Hiring team’s. Hiring team keeps its Capabilities. Values under env and headers stay on Studio mini.',
      ),
    );
    expect(followed, isEmpty);

    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expectNone(find.text('Make Studio mini follow Studio North?'));
    expect(followed, isEmpty);
    expect(
      tester.getSemantics(
        find.bySemanticsLabel('Studio mini follows Hiring team'),
      ),
      isSemantics(isFocused: true),
    );

    await tap(tester, follows(remote));
    await tap(tester, inMenu('Studio North'));
    await tap(
      tester,
      find.widgetWithText(PrimaryButton, 'Follow Studio North'),
    );

    expect(followed, [(remote, studio)]);
    expectOne(find.bySemanticsLabel('Studio mini follows Studio North'));
    expect(saved.last.hosts.single.follows, studio);
    semantics.dispose();
  });

  testWidgets('an offline host shows the Workspace it last followed and cannot '
      'change it; one this device lacks reads “another Workspace”', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    bridge.reaches[remote] = .offline;
    hostFollows[null] = const BridgeFollows(workspace: 'ops', name: 'Ops team');
    await show(tester, controller(settings: const AgentHostsSettings([mini])));

    expectOne(find.bySemanticsLabel('This Mac follows another Workspace'));
    expectNone(find.text('Ops team'));
    expect(
      tester.getSemantics(
        find.bySemanticsLabel('Studio mini follows Hiring team'),
      ),
      isSemantics(isEnabled: false),
    );
    await tap(tester, follows(remote));
    expectNone(find.text('Follow the Capabilities of'));
    expect(followed, isEmpty);
    semantics.dispose();
  });

  testWidgets('each connected host has its own switch for the daily version '
      'check, and one it refuses goes back', (tester) async {
    final semantics = tester.ensureSemantics();
    final hosts = controller(settings: const AgentHostsSettings([mini]));
    final links = hosts.links as FakeLinks
      ..versionChecks.addAll({null: true, remote: false});
    await show(tester, hosts);
    Matcher on(bool on) =>
        isSemantics(hasToggledState: true, isToggled: on, isEnabled: true);
    Finder check(String host) =>
        find.bySemanticsLabel('Check for new versions on $host');

    expectOne(
      find.textContaining(
        'It sends only the package names, to the registry this host uses.',
      ),
    );
    expect(tester.getSemantics(check('This Mac')), on(true));
    expect(tester.getSemantics(check('Studio mini')), on(false));
    await tap(tester, check('Studio mini'));
    expect(links.versionChecks, {null: true, remote: true});
    expect(tester.getSemantics(check('Studio mini')), on(true));

    links.versionCheckError = StateError('locked');
    await tap(tester, check('This Mac'));
    expect(tester.getSemantics(check('This Mac')), on(true));
    expectOne(
      find.textContaining(
        'Liquid did not change the version check on This Mac',
      ),
    );

    bridge.reaches[remote] = .offline;
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
    expect(
      tester.getSemantics(check('Studio mini')),
      isSemantics(isToggled: true, isEnabled: false),
    );
    semantics.dispose();
  });

  testWidgets('two hosts that report one name each keep their own switch for '
      'the version check', (tester) async {
    const twin = 'http://192.168.1.21:7350';
    final hosts = controller(
      settings: const AgentHostsSettings([
        mini,
        SavedAgentHost(name: 'Studio mini', address: twin, client: 'client-2'),
      ]),
    );
    final links = hosts.links as FakeLinks
      ..versionChecks.addAll({remote: true, twin: true});
    bridge.reaches[twin] = .connected;
    await show(tester, hosts);
    await tap(tester, find.byKey(const Key('version check $twin')));
    expect(links.versionChecks, containsPair(remote, true));
    expect(links.versionChecks, containsPair(twin, false));
  });

  testWidgets('a change meant for one host never reaches the host that '
      'replaced it, whose own switch is read', (tester) async {
    final hosts = controller(settings: const AgentHostsSettings([mini]));
    final links = hosts.links as FakeLinks
      ..versionChecks.addAll({null: true, remote: true})
      ..environments[remote] = 'env-old';
    await show(tester, hosts);
    EntrySwitch check() => tester.widget<EntrySwitch>(
      find.byKey(const Key('version check $remote')),
    );
    await tap(tester, follows(remote));
    await tap(tester, inMenu('Studio North'));

    links
      ..environments[remote] = 'env-new'
      ..versionChecks[remote] = true;
    await tap(
      tester,
      find.widgetWithText(PrimaryButton, 'Follow Studio North'),
    );
    expect(followed, isEmpty);
    await tap(tester, find.byWidget(check()));
    expect(links.versionChecks[remote], isTrue);

    links.versionChecks[remote] = false;
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
    expect(check().on, isFalse);
    await tap(tester, find.byWidget(check()));
    expect(links.versionChecks[remote], isTrue);
  });

  testWidgets('a row shows the Capabilities result it is given, with the '
      'host’s message and Retry', (tester) async {
    final hosts = controller(settings: const AgentHostsSettings([mini]));
    var retried = 0;
    await show(tester, hosts);
    expectNone(find.textContaining('Capabilities failed'));

    hosts.capabilitiesResults.value = {
      remote: CapabilitiesResult(
        'Capabilities failed 11:20',
        failed: true,
        message: 'permission denied (os error 13)',
        retry: () => retried++,
      ),
    };
    await tester.pumpAndSettle();

    expectOne(find.textContaining('Capabilities failed 11:20'));
    expectOne(find.text('permission denied (os error 13)'));
    await tap(tester, find.widgetWithText(SecondaryButton, 'Retry'));
    expect(retried, 1);
  });

  testWidgets('a host whose sets would be lost says so in warning and gets the '
      'Capabilities on Apply', (tester) async {
    final hosts = controller(settings: const AgentHostsSettings([mini]));
    var applied = 0;
    await show(tester, hosts);
    hosts.capabilitiesResults.value = {
      remote: CapabilitiesResult(
        'Capabilities not applied',
        message: '2 capability sets are not taken over.',
        apply: () => applied++,
      ),
    };
    await tester.pumpAndSettle();

    final warning = find.text('2 capability sets are not taken over.');
    final color = tester.element(warning).ws.warning;
    expect(tester.widget<Text>(warning).style!.color, color);
    expectNone(find.widgetWithText(SecondaryButton, 'Retry'));
    await tap(tester, find.widgetWithText(SecondaryButton, 'Apply'));
    expect(applied, 1);
    expectNone(find.text('Add its sets to this Workspace'));
  });

  testWidgets('beside Apply a host’s own sets can be added to the Workspace', (
    tester,
  ) async {
    final hosts = controller(settings: const AgentHostsSettings([mini]));
    var added = 0;
    await show(tester, hosts);
    hosts.capabilitiesResults.value = {
      remote: CapabilitiesResult(
        'Capabilities not applied',
        message: '2 capability sets are not in this Workspace.',
        apply: () {},
        addSets: () => added++,
      ),
    };
    await tester.pumpAndSettle();
    expectOne(find.widgetWithText(SecondaryButton, 'Apply'));
    expectOne(
      find.bySemanticsLabel(
        'Add the capability sets of ${mini.name} to this Workspace',
      ),
    );
    await tap(tester, find.text('Add its sets to this Workspace'));
    expect(added, 1);
  });

  test('a paired host that follows no Workspace follows the one it was paired '
      'from; one that follows a Workspace keeps it', () async {
    final hosts = controller();
    hostFollows
      ..remove(remote)
      ..['ws://lab:3774'] = studio;

    await hosts.pair(remote, 'AAAA-AAAA');
    await hosts.pair('ws://lab:3774', 'BBBB-BBBB');

    expect(followed, [(remote, hiring)]);
    expect(hosts.value.hosts.map((host) => host.follows), [hiring, studio]);
    expect(
      AgentHostsSettings.fromJson(saved.last.toJson()).hosts
          .map((host) => host.follows),
      [hiring, studio],
    );
  });

  test('a connected host that follows none is set to the Workspace it last '
      'followed, and This Mac to the current Workspace', () async {
    final hosts = controller(
      settings: AgentHostsSettings([mini.copyWith(follows: studio)]),
    );
    hostFollows.clear();

    await hosts.refreshFollows(remote);
    await hosts.refreshFollows(null);

    expect(followed, [(remote, studio), (null, hiring)]);
    expect(hosts.followsOf(null), hiring);
  });

  test('a host that replaces another one while that is read is not made to '
      'follow its Workspace', () async {
    late final FakeLinks links;
    reading = () async => links.environments[remote] = 'env-new';
    final hosts = controller(settings: const AgentHostsSettings([mini]));
    links = hosts.links as FakeLinks..environments[remote] = 'env-old';
    hostFollows.clear();

    await expectLater(hosts.refreshFollows(remote), throwsStateError);
    expect(followed, isEmpty);
  });

  test('a Workspace chosen while the host is being read is not replaced by '
      'the older answer', () async {
    final answered = Completer<void>();
    reading = () => answered.future;
    final hosts = controller(settings: const AgentHostsSettings([mini]));

    final read = hosts.refreshFollows(remote);
    await hosts.follow(remote, studio);
    answered.complete();
    await read;

    expect(hosts.followsOf(remote), studio);
  });

  test('a host follows the Capabilities Area of a Workspace, and one this '
      'device has not opened yet by its folder', () async {
    final workspaces = await Workspaces.load(
      '/workspaces',
      (dir) async => (state: null, problem: null, unopened: null),
    );
    await workspaces.create();

    final listed = followable(workspaces, const {'Workspace': 'area-1'});

    expect(listed.all.map((follows) => follows.workspace), [
      'area-1',
      workspaces.entries.last.dir,
    ]);
    expect(listed.current.workspace, workspaces.entries.last.dir);
  });

  test('the Area id of a Workspace is kept on this device', () async {
    final hosts = controller();

    await hosts.rememberArea('Workspace', 'area-1');
    await hosts.rememberArea('Workspace', 'area-1');

    expect(saved, hasLength(1));
    expect(AgentHostsSettings.fromJson(saved.last.toJson()).areas, {
      'Workspace': 'area-1',
    });
  });

  test('a host that connects is asked which Workspace it follows', () async {
    final links = FakeLinks(switched, hostFollows: hostFollows);
    final hosts = AgentHostsController(
      settings: const AgentHostsSettings([mini]),
      bridge: bridge,
      save: (next) async => saved.add(next),
      links: links,
      workspaces: () => (all: const [hiring, studio], current: hiring),
    );
    hostFollows[remote] = studio;

    links.reach(remote);
    await pumpEventQueue();

    expect(hosts.followsOf(remote), studio);
    expect(hosts.followsOf(null), isNull);
    hosts.dispose();
  });

  testWidgets('a connected host that did not say which Workspace it follows '
      'is asked again', (tester) async {
    var fails = true;
    reading = () async {
      if (fails) throw StateError('timed out');
    };
    final hosts = controller();
    (hosts.links as FakeLinks).reach(null);
    await tester.pump();
    expect(hosts.followsOf(null), isNull);

    fails = false;
    await tester.pump(AgentHostsController.again);
    expect(hosts.followsOf(null), studio);
    hosts.dispose();
  });

  testWidgets('the Settings nav is 200 px wide and shows every page without '
      'scrolling', (tester) async {
    await show(tester, controller());
    final nav = find.ancestor(
      of: find.byKey(const Key('settings-search')),
      matching: find.byKey(const Key('settings-nav')),
    );
    expect(tester.getSize(nav).width, 200);
    expect(
      tester
          .state<ScrollableState>(
            find.descendant(of: nav, matching: find.byType(Scrollable)).last,
          )
          .position
          .maxScrollExtent,
      0,
    );
  });
}
