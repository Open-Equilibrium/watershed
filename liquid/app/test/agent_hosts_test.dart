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
import 'package:liquid/src/rust/api/hosts.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/workspace/workspaces.dart';

import 'chat_kit.dart' show ChatBench;
import 'fake_backend.dart';
import 'focus_kit.dart';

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
  HostBackend host(String? address, [String? environment]) =>
      _LinkedHost(this, address, environment);

  @override
  String? environmentOf(String? address) => environments[address];

  final environments = <String?, String>{};

  final versionChecks = <String?, bool>{};
  Object? versionCheckError;

  final reachable = <String?>{};

  @override
  final ValueNotifier<int> connections = ValueNotifier(0);

  @override
  bool pairingRefused(String address) => false;

  @override
  bool online(String? address) => reachable.contains(address);

  void reach(String? address) {
    reachable.add(address);
    connections.value++;
  }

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

class _LinkedHost(
  final FakeLinks links,
  final String? address,
  final String? asked,
) extends FakeAgentHost {
  void _reached() {
    if (asked != null && asked != links.environmentOf(address)) {
      throw StateError('another host');
    }
  }

  @override
  Future<BridgeFollows?> capabilitiesFollows() async {
    final reported = links.hostFollows[address];
    await links.reading?.call();
    return reported;
  }

  @override
  Future<void> capabilitiesFollow(BridgeFollows follows) async {
    _reached();
    links.followed.add((address, follows));
    links.hostFollows[address] = follows;
  }

  @override
  Future<BridgeVersions> capabilitiesVersions() async => BridgeVersions(
    check: links.versionChecks[address] ?? (throw StateError('no answer')),
    servers: const [],
  );

  @override
  Future<void> capabilitiesSetVersionCheck(bool on) async {
    _reached();
    if (links.versionCheckError case final error?) throw error;
    links.versionChecks[address] = on;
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
    final shortcuts = ShortcutController();
    final state = SessionState(FakeAgentHost());
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(
      tester,
      AgentShell(state: state, shortcuts: shortcuts, agentHosts: hosts),
    );
    await openAgentHosts(tester);
  }

  testWidgets('host setup explains isolation once across settings reloads', (
    tester,
  ) async {
    final hosts = controller();
    await show(tester, hosts);
    expectOne(find.text('Isolate the agent host before use'));
    expectOne(
      find.textContaining('Liquid enforces Workspace rights separately.'),
    );
    await hosts.pin(null, pinned: true);
    final settings = AgentHostsSettings.fromJson(saved.last.toJson());
    await tester.pumpWidget(const SizedBox());
    await show(tester, controller(settings: settings));
    expectNone(find.text('Isolate the agent host before use'));
  });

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
    await hoverTap(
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
      expect(settings.withArea('Workspace', 'area-1').toJson()['areas'], {
        'Workspace': 'area-1',
      });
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

  testWidgets(
    'a refused pairing can be replaced without losing unsent messages',
    (tester) async {
      final state = SessionState(null);
      FakeAgentHost studioHost() => FakeAgentHost()..environment = 'studio';
      await state.addHost(remote, studioHost());
      await state.openThread('thread-1', address: remote, root: acmeRoot);
      final key = draftOfThread(state.thread.key);
      state.composerDrafts.merge(key, 'Keep this');
      state.failHost(
        remote,
        hostProblem(
          remote,
          "Meta-Harness at $remote no longer accepts this device's pairing; pair this device again.",
        ),
      );
      final hosts = AgentHostsController(
        settings: const AgentHostsSettings([miniActive], {}, {remote}),
        bridge: bridge,
        links: RustAgentHostLinks(
          state,
          const {},
          open: (_) async => studioHost(),
          machineOf: (_) async => 'server',
        ),
        save: (next) async => saved.add(next),
        workspaces: () => (all: const [hiring], current: hiring),
      );
      addTearDown(hosts.dispose);
      await show(tester, hosts);
      await tap(tester, find.widgetWithText(GhostButton, 'Add agent host'));
      final fields = find.descendant(
        of: find.byType(Dialog),
        matching: find.byType(TextField),
      );
      await tester.enterText(fields.first, remote);
      await tester.enterText(fields.last, 'AAAA-AAAA');
      await tap(tester, find.widgetWithText(PrimaryButton, 'Add agent host'));
      expect(state.answers(remote), isTrue);
      expect(hosts.value.hosts.single.active, isTrue);
      expect(hosts.value.pinned, contains(remote));
      expect(state.composerDrafts.holds(key), isTrue);
      await expectLater(
        hosts.pair(remote, 'AAAA-AAAA'),
        throwsA(isA<AgentHostsError>()),
      );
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
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expectOne(
      find.text(
        'Could not add the agent host; nothing changed in Liquid. That pairing code is wrong, already used or expired.',
      ),
    );
    expect(saved.single.isolationShown, isTrue);
    expect(saved.single.hosts, isEmpty);
    saved.clear();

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

    studio.session.fail('the host is down');
    await tester.pump(const Duration(seconds: 2));
    expectOne(find.textContaining('Studio mini is reconnecting.'));
  });

  testWidgets('a conflicting file can stop removal before forgetting a host', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1600, 1000));
    final hosts = controller(settings: const AgentHostsSettings([mini]));
    final host = FakeAgentHost();
    final state = SessionState(null);
    await state.addHost(remote, host);
    await state.openThread('thread-1', address: remote, root: acmeRoot);
    await pumpApp(tester, AgentShell(state: state, agentHosts: hosts));
    await ChatBench(tester, host, state).conflictingFile();
    await openAgentHosts(tester);
    await chooseInRow(tester, remote, 'Remove from this device…');
    await tap(tester, find.widgetWithText(DangerButton, 'Remove host'));
    expect(bridge.calls, isNot(contains('forget $remote')));
    await tap(tester, find.text('Cancel'));
    expect(hosts.value.hosts, [mini]);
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

  test(
    'the same agent host under another address is refused by its name',
    () async {
      const lab = 'ws://10.0.0.7:3774';
      final hosts = AgentHostsController(
        settings: const AgentHostsSettings([mini]),
        bridge: bridge,
        save: (next) async => saved.add(next),
        links: FakeLinks(switched)
          ..environments.addAll({remote: 'env-1', lab: 'env-1'}),
        workspaces: () => (all: const [hiring], current: hiring),
      );

      await expectLater(
        hosts.pair(lab, 'AAAA-AAAA'),
        throwsA(
          isA<AgentHostsError>().having(
            (error) => error.message,
            'message',
            contains(mini.name),
          ),
        ),
      );
      expect(saved.last.hosts.map((host) => host.address), [remote]);
      expect(bridge.calls.last, 'forget $lab');
    },
  );

  test('saving keeps an agent host another Liquid added', () async {
    final folder = await Directory.systemTemp.createTemp('liquid-hosts');
    addTearDown(() => folder.delete(recursive: true));
    final file = SettingsFile(File('${folder.path}/agent-hosts.json'), fail);
    const lab = SavedAgentHost(
      name: 'Lab',
      address: 'ws://10.0.0.7:3774',
      client: client,
    );
    Future<Iterable<String>> kept() async =>
        (await AgentHostsSettings.load(file)).hosts.map((host) => host.address);
    const loaded = AgentHostsSettings([mini]);
    final save = AgentHostsSettings.savedIn(file, loaded);
    await file.save(const AgentHostsSettings([mini, lab]).toJson());
    await save(loaded);
    expect(await kept(), [remote, lab.address]);
    await save(const AgentHostsSettings());
    expect(await kept(), [lab.address]);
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
        find.bySemanticsLabel(RegExp('^Studio mini follows Hiring team')),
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
    await tester.ensureVisible(check('Studio mini'));
    await tap(tester, check('Studio mini'));
    expect(links.versionChecks, {null: true, remote: true});
    expect(tester.getSemantics(check('Studio mini')), on(true));

    links.versionCheckError = StateError('locked');
    await tester.ensureVisible(check('This Mac'));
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
    await tester.ensureVisible(find.byKey(const Key('version check $twin')));
    await tap(tester, find.byKey(const Key('version check $twin')));
    expect(links.versionChecks, {remote: true, twin: false});
  });

  test('a host that follows a Workspace keeps it when paired, and one that '
      'forgot it gets it again', () async {
    final hosts = controller(
      settings: AgentHostsSettings([mini.copyWith(follows: studio)]),
    );
    hostFollows.clear();
    await hosts.refreshFollows(remote);
    expect(followed, [(remote, studio)]);

    hostFollows['ws://lab:3774'] = studio;
    await hosts.pair('ws://lab:3774', 'BBBB-BBBB');
    expect(followed, [(remote, studio)]);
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
    await tester.ensureVisible(find.byWidget(check()));
    await tap(tester, find.byWidget(check()));
    expect(links.versionChecks[remote], isTrue);

    links.versionChecks[remote] = false;
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
    expect(check().on, isFalse);
    await tester.ensureVisible(find.byWidget(check()));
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
    expectOne(warning);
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

  test('a Workspace with a known Area is followed by that Area', () async {
    final workspaces = await Workspaces.load(
      '/workspaces',
      (dir, _) async => (state: null, problem: null, unopened: null),
    );
    final listed = followable(workspaces, const {'Workspace': 'area-1'});
    expect(listed.current!.workspace, 'area-1');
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

  test('a host that cannot start sessions is not kept as the choice', () async {
    final hosts = controller(
      settings: const AgentHostsSettings([mini]),
      switchFailure: 'no answer',
    );
    await expectLater(hosts.use(remote), throwsA(isA<AgentHostsError>()));
    expect(saved.map((next) => next.activeAddress), [remote, null]);
  });

  testWidgets('a connected host that did not say which Workspace it follows '
      'is asked again', (tester) async {
    var asked = 0;
    reading = () async {
      if (asked++ == 0) throw StateError('timed out');
    };
    final hosts = controller();
    final links = hosts.links as FakeLinks;
    links.reach(null);
    await tester.pump();
    links.connections.value++;
    await tester.pump();
    expect(asked, 1);
    await tester.pump(AgentHostsController.again);
    expect(hosts.followsOf(null), studio);
    hosts.dispose();
  });
}
