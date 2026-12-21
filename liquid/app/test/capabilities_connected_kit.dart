import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/capabilities/connected.dart';
import 'package:liquid/src/capabilities/sidebar.dart';
import 'package:liquid/src/capabilities/sync_report.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'capabilities_host_fake.dart';
import 'capabilities_workspace_fake.dart';
import 'fake_workspace.dart';

const mine = BridgeFollows(workspace: capsArea, name: 'Studio North');
const githubJson = '{"command":"gh","env":{"GITHUB_TOKEN":null}}';

class _Workspace extends FakeWorkspace {
  @override
  Future<List<BridgeCodeReview>> capabilitiesCodeReviews() async => const [];
}

Finder inSidebar(String text) => find.descendant(
  of: find.byType(CapabilitiesSidebar),
  matching: find.text(text),
);

String metaOf(WidgetTester tester) => tester
    .widget<Text>(find.byKey(const Key('capability meta')))
    .textSpan!
    .toPlainText();

class ConnectedKit {
  late FakeCapabilities api;
  late FakeHostLinks links;
  late ConnectedCapabilities connected;

  Future<void> show(
    WidgetTester tester, {
    bool seed = true,
    Map<CapabilityBlock, Object> macBlocks = const {},
    Map<CapabilityBlock, Object>? buildBlocks,
    Size size = const Size(1400, 900),
    Brightness brightness = Brightness.light,
    void Function(ConnectedKit kit)? arrange,
  }) async {
    await tester.binding.setSurfaceSize(size);
    final fake = _Workspace();
    api = FakeCapabilities(fake);
    if (seed) {
      await api.seed();
      api.code[api.idOf('github.json')] = githubJson;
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
    arrange?.call(this);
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
        theme: liquidTheme(brightness),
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
}

Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 4; i++) {
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
  }
}
