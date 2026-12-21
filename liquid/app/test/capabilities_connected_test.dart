import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/capabilities/connected.dart';
import 'package:liquid/src/capabilities/sidebar.dart';
import 'package:liquid/src/capabilities/sync_report.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'capabilities_workspace_fake.dart';
import 'capabilities_host_fake.dart';
import 'fake_workspace.dart';

const mine = BridgeFollows(workspace: capsArea, name: 'Studio North');
const before = '{"command":"gh","env":{"GITHUB_TOKEN":null}}';
const broken = '{"command":"gh" oops';
const after = '{"command":"gh2","env":{"GITHUB_TOKEN":null}}';

class _Workspace extends FakeWorkspace {
  @override
  Future<List<BridgeCodeReview>> capabilitiesCodeReviews() async => const [];
}

Finder _inSidebar(String text) => find.descendant(
  of: find.byType(CapabilitiesSidebar),
  matching: find.text(text),
);

String _meta(WidgetTester tester) => tester
    .widget<Text>(find.byKey(const Key('capability meta')))
    .textSpan!
    .toPlainText();

void main() {
  late FakeCapabilities api;
  late FakeHostLinks links;
  late ConnectedCapabilities connected;

  Future<void> show(
    WidgetTester tester, {
    bool seed = true,
    Map<CapabilityBlock, Object> macBlocks = const {},
    Map<CapabilityBlock, Object>? buildBlocks,
  }) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    final fake = _Workspace();
    api = FakeCapabilities(fake);
    if (seed) {
      await api.seed();
      api.code[api.idOf('github.json')] = before;
    }
    final workspace = WorkspaceState(fake);
    workspace.open.value = await workspace.start();
    final buildFollows = buildBlocks == null ? other : mine;
    links = FakeHostLinks()
      ..hosts[null] = FakeHost({...macBlocks})
      ..hosts[build] = FakeHost({...?buildBlocks})
      ..following[null] = mine
      ..following[build] = buildFollows
      ..up.addAll([null, build])
      ..answer = (text) => text.contains('oops')
          ? const BridgeCheck(
              checked: true,
              diagnostics: [BridgeDiagnostic(line: 1, message: 'expected ,')],
            )
          : const BridgeCheck(checked: true, diagnostics: []);
    links.hosts[null]!.values = const [
      BridgeValueKeys(server: 'github', env: ['GITHUB_TOKEN'], headers: []),
    ];
    final hosts = AgentHostsController(
      settings: AgentHostsSettings([
        saved('Build server', build, follows: buildFollows),
      ]),
      bridge: FakeBridge(),
      save: (_) async {},
      links: links,
      workspaces: () => (all: const [mine, other], current: mine),
    );
    connected = ConnectedCapabilities(
      workspace: workspace,
      api: api,
      hosts: hosts,
      folder: folder,
    );
    addTearDown(() {
      connected.dispose();
      hosts.dispose();
      workspace.dispose();
    });
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: AgentShell(
          state: SessionState(null),
          workspace: workspace,
          capabilities: connected.state,
        ),
      ),
    );
    await settle(tester);
    await tester.tap(find.byTooltip('Capabilities'));
    await settle(tester);
  }

  Future<void> typeCode(WidgetTester tester, String text) async {
    await tester.enterText(find.byKey(const Key('capability code')), text);
    await settle(tester);
  }

  testWidgets('an MCP server goes to the following host once its check '
      'passes, and a host-side change can be taken over', (tester) async {
    await show(tester);
    final github = server('github');
    await tester.tap(_inSidebar('github.json'));
    await settle(tester);
    expect(find.text('on host'), findsOneWidget);
    expect(links.hosts[null]!.blocks[github], before);

    await typeCode(tester, broken);
    expect(find.text('1 error'), findsOneWidget);
    expect(
      tester.widget<Text>(find.byKey(const Key('held back'))).data,
      'Not sent until the error is fixed',
    );
    expect(links.hosts[null]!.blocks[github], before);

    links.hosts[null]!.values = const [];
    await typeCode(tester, after);
    expect(find.text('1 error'), findsNothing);
    expect(find.byKey(const Key('held back')), findsNothing);
    expect(links.hosts[null]!.blocks[github], after);
    expect(find.text('not set'), findsOneWidget);
    expect(links.applied, isNot(contains(build)));
    expect(links.hosts[build]!.blocks, isEmpty);

    links.hosts[null]!.blocks[github] = '{"command":"gh3"}';
    connected.sync.edited();
    await settle(tester);
    expect(_meta(tester), startsWith('MCP server · Claude Code and Codex'));
    expect(find.text('Differs on This Mac'), findsOneWidget);
    await tester.tap(_inSidebar('calendar.json'));
    await settle(tester);
    expect(
      find.descendant(
        of: find.byType(CapabilitiesSidebar),
        matching: find.text('Differs'),
      ),
      findsOneWidget,
    );

    await tester.tap(_inSidebar('github.json'));
    await settle(tester);
    await tester.tap(find.text('Differs on This Mac'));
    await settle(tester);
    await tester.tap(find.text('Take over'));
    await settle(tester);
    expect(api.calls, contains('take over github from This Mac'));
    expect(find.text('Differs on This Mac'), findsNothing);
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('capability code')))
          .controller!
          .text,
      contains('gh3'),
    );
  });

  testWidgets('a server only on a host shows as a pale row that offers '
      'Take over', (tester) async {
    await show(tester);
    links.hosts[null]!.blocks[server('deploy')] = '{"url":"x"}';
    connected.sync.edited();
    await settle(tester);

    final row = _inSidebar('deploy.json');
    expect(row, findsOneWidget);
    expect(
      tester.widget<Text>(row).style?.color,
      tester.element(row).ws.textFaint,
    );
    expect(
      find.bySemanticsLabel('deploy.json, differs, only on an agent host'),
      findsOneWidget,
    );

    await tester.tap(row);
    await settle(tester);
    expect(_meta(tester), 'MCP server · Claude Code and Codex');
    await tester.tap(find.text('Differs on This Mac'));
    await settle(tester);
    expect(find.text('deploy.json is only on This Mac'), findsOneWidget);
    await tester.tap(find.text('Take over'));
    await settle(tester);
    expect(api.calls, contains('take over deploy from This Mac'));
    expect(api.mcp.values, contains('deploy.json'));
  });

  testWidgets('a first open whose hosts agree is taken over once, and the '
      'Workspace goes out although the Workspace reads its import late', (
    tester,
  ) async {
    await show(tester, seed: false, macBlocks: {github: before});

    expect(api.calls.where((call) => call.startsWith('import')), hasLength(1));
    expect(connected.sync.firstOpen, isNull);
    expect(api.code[api.idOf('github.json')], before);
    expect(links.applied, contains(null));
  });

  testWidgets('taking over a first open whose hosts differ clears the page and '
      'sends the Workspace once', (tester) async {
    await show(
      tester,
      seed: false,
      macBlocks: {github: before},
      buildBlocks: {github: '{"command":"gh2"}'},
    );
    expect(connected.sync.firstOpen, isNotNull);

    await connected.sync.firstOpen!.hosts.first.takeOver!();
    await settle(tester);

    expect(api.calls.where((call) => call.startsWith('import')), hasLength(1));
    expect(connected.sync.firstOpen, isNull);
    expect(api.code[api.idOf('github.json')], before);
    expect(links.applied, contains(null));
  });

  testWidgets('a skill’s Page and other files say why the skill waits, '
      'naming the file that holds it', (tester) async {
    await show(tester);
    final script = api.idOf('scripts/budget_check.py');
    api.code[script] = 'import sys\noops\n';
    connected.sync.edited();
    await settle(tester);

    await tester.tap(_inSidebar('budget-check'));
    await settle(tester);
    expect(
      tester.widget<Text>(find.byKey(const Key('held back'))).data,
      'Not sent until the error in budget_check.py is fixed',
    );

    await tester.tap(find.byTooltip('Show budget-check files'));
    await settle(tester);
    await tester.tap(_inSidebar('reference.md'));
    await settle(tester);
    expect(
      tester.widget<Text>(find.byKey(const Key('held back'))).data,
      'Not sent until the error in budget_check.py is fixed',
    );

    api.code[script] = 'import sys\n';
    connected.sync.edited();
    await settle(tester);
    expect(find.byKey(const Key('held back')), findsNothing);
  });

  testWidgets(
    'a Page that links GitHub says which host cannot read the links',
    (tester) async {
      await show(tester);
      api.githubLinks.add(api.idOf('Code review'));
      links.githubStatuses[null] = const BridgeGitHubStatus(
        state: BridgeGitHubState.signedOut,
      );
      await connected.state.load();
      await settle(tester);

      expect(
        find.text(
          'This Mac can’t read GitHub links: Sign in with gh auth login on This Mac.',
        ),
        findsOneWidget,
      );
    },
  );
}

Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 4; i++) {
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
  }
}
