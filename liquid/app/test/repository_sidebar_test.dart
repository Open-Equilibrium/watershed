import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit(statusBar: true);

  Finder inSidebar(String text) =>
      find.descendant(of: find.byType(Sidebar), matching: find.text(text));

  testWidgets('a repository Source reads as a GitHub repository, folded or '
      'expanded', (tester) async {
    final handle = tester.ensureSemantics();
    await kit.show(tester, const [], fresh: true);
    final area = kit.fake.areas.single.id;
    await kit.fake.addRepositorySource(
      area: area,
      repository: const BridgeSourceRepository(
        owner: 'Open-Equilibrium',
        name: 'watershed',
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.bySemanticsLabel('watershed, GitHub repository, collapsed'),
      findsOneWidget,
    );
    await tester.tap(inSidebar('watershed'));
    await tester.pumpAndSettle();
    expect(
      find.bySemanticsLabel('watershed, GitHub repository, expanded'),
      findsOneWidget,
    );
    handle.dispose();
  });

  testWidgets('a repository Source unfolds into its lists and opens one', (
    tester,
  ) async {
    await kit.show(tester, const [], fresh: true);
    final area = kit.fake.areas.single.id;
    await kit.fake.addRepositorySource(
      area: area,
      repository: const BridgeSourceRepository(
        owner: 'Open-Equilibrium',
        name: 'watershed',
      ),
    );
    await tester.pumpAndSettle();
    expect(inSidebar('Pull requests'), findsNothing);

    await tester.tap(inSidebar('watershed'));
    await tester.pumpAndSettle();
    expect(inSidebar('Pull requests'), findsOneWidget);
    expect(inSidebar('Issues'), findsOneWidget);
    expect(inSidebar('Branches'), findsOneWidget);

    await tester.tap(inSidebar('Issues'));
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value?.list, BridgeSourceList.issues);
    expect(find.byKey(const Key('refresh')), findsOneWidget);
  });

  testWidgets('a repository Source row’s menu reads through another host '
      'and removes the Source', (tester) async {
    const project = BridgeHostProject(
      root: '/work/watershed',
      title: 'watershed',
      remoteUrl: 'git@github.com:Open-Equilibrium/watershed.git',
    );
    final mac = FakeAgentHost()..gitProjectList = [project];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await session.addHost(
      'ws://build.local:3774',
      FakeAgentHost()
        ..environment = 'env-build'
        ..hostName = 'Build box'
        ..gitProjectList = [project],
    );
    await kit.show(tester, const [], fresh: true, session: session);
    final area = kit.fake.areas.single.id;
    final source = await kit.fake.addRepositorySource(
      area: area,
      repository: const BridgeSourceRepository(
        owner: 'Open-Equilibrium',
        name: 'watershed',
      ),
    );
    kit.fake.readThroughs[source] = 'env-fake';
    await tester.pumpAndSettle();

    final row = find.byKey(ValueKey('repository:$source'));
    await tester.tap(inSidebar('watershed'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    for (final entry in [
      'Refresh',
      'Open on GitHub',
      'Read through',
      'Change repository…',
      'Remove Source…',
    ]) {
      expect(find.text(entry), findsOneWidget, reason: entry);
    }
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    await tester.tap(
      find.descendant(of: row, matching: find.byTooltip('More actions')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Read through'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Build box'));
    await tester.pumpAndSettle();
    expect(kit.fake.readThroughs[source], 'env-build');

    await tester.tap(inSidebar('watershed'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove Source…'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(DangerButton, 'Remove Source'));
    await tester.pumpAndSettle();
    expect(kit.fake.sourceList[area], isEmpty);
  });
}
