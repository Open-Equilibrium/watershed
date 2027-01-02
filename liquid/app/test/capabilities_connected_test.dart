import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/github.dart';

import 'capabilities_connected_kit.dart';
import 'capabilities_host_fake.dart';
import 'capabilities_kit.dart';
import 'focus_kit.dart';
import 'repository_kit.dart' show watershedRepository;
import 'steps_kit.dart';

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

  testWidgets('renaming a script to JSON rechecks before sending', (
    tester,
  ) async {
    await show(tester);
    final block = skill('budget-check');
    final host = kit.links.hosts[null]!;
    const path = 'scripts/budget_check.py';
    final id = kit.core.idOf(path);
    final before = host.blocks[block] as Map<String, String>;
    expect(before[path], 'import sys\n');
    await kit.connected.state.rename(id, 'scripts/settings.json');
    await settle(tester);
    expect(host.blocks[block], before);
    expect(kit.connected.checks.errorsOf(id), isNotEmpty);
  });

  testWidgets('an MCP server goes to the following host once its check '
      'passes, and what changed on the host can be imported', (tester) async {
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
    expect(find.text('Changed on This Mac'), findsOneWidget);
    await tester.tap(find.text('Changed on This Mac'));
    await settle(tester);
    await tester.tap(find.text('Import 1 change'));
    await settle(tester);
    expect(jsonDecode(kit.core.codeOf('github.json')), {'command': 'gh3'});
    expect(find.text('Changed on This Mac'), findsNothing);
    await tester.tap(inSidebar('calendar'));
    await settle(tester);
    await tester.tap(inSidebar('github'));
    await settle(tester);
    expect(
      tester.widget<TextField>(keyed('server target')).controller!.text,
      'gh3',
    );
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
    expect(find.text('Review'), findsOneWidget);
    expect(find.textContaining('They keep their versions'), findsOneWidget);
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

      expectText(
        'This Mac can’t read GitHub links: Sign in with gh auth login on This Mac.',
      );
    },
  );
}
