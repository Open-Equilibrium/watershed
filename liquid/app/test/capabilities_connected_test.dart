import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/sidebar.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/theme/theme.dart';

import 'capabilities_connected_kit.dart';
import 'capabilities_host_fake.dart';
import 'capabilities_kit.dart';
import 'focus_kit.dart';
import 'repository_kit.dart' show watershedRepository;

const before = githubJson;
const broken = '{"command":"gh" oops';
const after = '{"command":"gh2","env":{"GITHUB_TOKEN":null}}';

void main() {
  final kit = ConnectedKit();
  final show = kit.show;

  Future<void> editAs(WidgetTester tester, String choice) async {
    await tester.tap(moreActions);
    await settle(tester);
    await tester.tap(find.text(choice));
    await settle(tester);
  }

  Future<void> typeCode(WidgetTester tester, String text) async {
    await enterCode(tester, find.byKey(const Key('capability code')), text);
    await settle(tester);
  }

  testWidgets('an MCP server goes to the following host once its check '
      'passes, and a host-side change can be taken over', (tester) async {
    await show(tester);
    final github = server('github');
    await tester.tap(inSidebar('github'));
    await settle(tester);
    await editAs(tester, 'Edit as JSON');
    expect(find.text('on host'), findsOneWidget);
    expect(kit.links.hosts[null]!.blocks[github], before);

    await typeCode(tester, broken);
    expect(find.text('1 error'), findsOneWidget);
    expect(
      tester.widget<Text>(find.byKey(const Key('held back'))).data,
      'Not sent until the error is fixed',
    );
    expect(kit.links.hosts[null]!.blocks[github], before);

    kit.links.hosts[null]!.values = const [];
    await typeCode(tester, after);
    expect(find.text('1 error'), findsNothing);
    expect(find.byKey(const Key('held back')), findsNothing);
    expect(kit.links.hosts[null]!.blocks[github], after);
    expect(find.text('not set'), findsOneWidget);
    expect(kit.links.applied, isNot(contains(build)));
    expect(kit.links.hosts[build]!.blocks, isEmpty);

    kit.links.hosts[null]!.blocks[github] = '{"command":"gh3"}';
    kit.connected.sync.edited();
    await settle(tester);
    expect(metaOf(tester), startsWith('MCP server'));
    expect(find.text('Differs on This Mac'), findsOneWidget);
    await tester.tap(inSidebar('calendar'));
    await settle(tester);
    expect(
      find.descendant(
        of: find.byType(CapabilitiesSidebar),
        matching: find.text('Differs'),
      ),
      findsOneWidget,
    );

    await tester.tap(inSidebar('github'));
    await settle(tester);
    await tester.tap(find.text('Differs on This Mac'));
    await settle(tester);
    await tester.tap(find.text('Take over'));
    await settle(tester);
    expect(jsonDecode(kit.core.codeOf('github.json')), {'command': 'gh3'});
    expect(find.text('Differs on This Mac'), findsNothing);
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('server target')))
          .controller!
          .text,
      'gh3',
    );
  });

  testWidgets('a server only on a host shows as a pale row that offers '
      'Take over', (tester) async {
    await show(tester);
    kit.links.hosts[null]!.blocks[server('deploy')] = '{"url":"x"}';
    kit.connected.sync.edited();
    await settle(tester);

    final row = inSidebar('deploy');
    expect(row, findsOneWidget);
    expect(
      tester.widget<Text>(row).style?.color,
      tester.element(row).ws.textFaint,
    );
    expect(
      find.bySemanticsLabel('deploy, differs, only on an agent host'),
      findsOneWidget,
    );

    await tester.tap(row);
    await settle(tester);
    expect(metaOf(tester), 'MCP server');
    await tester.tap(find.text('Differs on This Mac'));
    await settle(tester);
    expect(find.text('deploy.json is only on This Mac'), findsOneWidget);
    await tester.tap(find.text('Take over'));
    await settle(tester);
    expect(jsonDecode(kit.core.codeOf('deploy.json')), {'url': 'x'});
  });

  testWidgets('a first open whose hosts agree is taken over once, and the '
      'Workspace goes out although the Workspace reads its import late', (
    tester,
  ) async {
    await show(tester, seed: false, macBlocks: {github: before});

    expect(kit.core.called('capabilities_import'), hasLength(1));
    expect(kit.connected.sync.firstOpen, isNull);
    expect(jsonDecode(kit.core.codeOf('github.json')), jsonDecode(before));
    expect(kit.links.applied, contains(null));
  });

  testWidgets('taking over a first open whose hosts differ clears the page and '
      'sends the Workspace once', (tester) async {
    await show(
      tester,
      seed: false,
      macBlocks: {github: before},
      buildBlocks: {github: '{"command":"gh2"}'},
    );
    expect(kit.connected.sync.firstOpen, isNotNull);

    await kit.connected.sync.firstOpen!.hosts.first.takeOver!();
    await settle(tester);

    expect(kit.core.called('capabilities_import'), hasLength(1));
    expect(kit.connected.sync.firstOpen, isNull);
    expect(jsonDecode(kit.core.codeOf('github.json')), jsonDecode(before));
    expect(kit.links.applied, contains(null));
  });

  testWidgets('Start empty on the first open leaves the hosts as they are and '
      'opens the Area for new items', (tester) async {
    await show(
      tester,
      seed: false,
      macBlocks: {github: before},
      buildBlocks: {github: '{"command":"gh2"}'},
    );
    await tester.tap(find.text('Start empty'));
    await settle(tester);

    expect(kit.connected.sync.firstOpen, isNull);
    expect(find.text('Start empty'), findsNothing);
    expect(kit.core.tree.mcpServers, isEmpty);
    expect(kit.links.hosts[null]!.blocks[github], before);
    expect(inSidebar('github'), findsOneWidget);
  });

  testWidgets('a skill’s Page and other files say why the skill waits, '
      'naming the file that holds it', (tester) async {
    await show(tester);
    const script = 'scripts/budget_check.py';
    kit.core.setCode(script, 'import sys\noops\n');
    await settle(tester);

    await tester.tap(inSidebar('budget-check'));
    await settle(tester);
    expect(
      tester.widget<Text>(find.byKey(const Key('held back'))).data,
      'Not sent until the error in budget_check.py is fixed',
    );

    await tester.tap(find.byTooltip('Show budget-check files'));
    await settle(tester);
    await tester.tap(inSidebar('reference.md'));
    await settle(tester);
    expect(
      tester.widget<Text>(find.byKey(const Key('held back'))).data,
      'Not sent until the error in budget_check.py is fixed',
    );

    kit.core.setCode(script, 'import sys\n');
    await settle(tester);
    expect(find.byKey(const Key('held back')), findsNothing);
  });

  testWidgets(
    'a Page that links GitHub says which host cannot read the links',
    (tester) async {
      await show(tester);
      kit.links.githubStatuses[null] = const BridgeGitHubStatus(
        state: .signedOut,
      );
      final source = kit.core.addRepository(
        kit.core.areas.first.id,
        watershedRepository,
      );
      final open = kit.core
          .now((bridge) => bridge.sourceTabs(sourceId: source))
          .firstWhere((tab) => tab.list == .pullRequests);
      kit.core.writeInto(
        'Code review',
        '[Open](liquid://source/$source/pulls/${open.id})',
      );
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
