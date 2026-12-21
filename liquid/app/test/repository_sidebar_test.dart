import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/repository_reads.dart';
import 'package:liquid/src/workspace/repository_rows.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'page_kit.dart';
import 'repository_kit.dart';

void main() {
  final kit = PageKit(statusBar: true);

  Finder inSidebar(String text) =>
      inside(find.byType(Sidebar), find.text(text));

  testWidgets('a repository Source reads as a GitHub repository, folded or '
      'expanded', (tester) async {
    final handle = tester.ensureSemantics();
    await kit.show(tester, const [], fresh: true);
    final area = kit.fake.areas.single.id;
    await kit.fake.addRepositories(
      area: area,
      repositories: const [watershedRepository],
    );
    await tester.pumpAndSettle();
    expectOne(find.bySemanticsLabel('watershed, GitHub repository, collapsed'));
    await tap(tester, inSidebar('watershed'));
    expectOne(find.bySemanticsLabel('watershed, GitHub repository, expanded'));
    handle.dispose();
  });

  testWidgets('a repository Source unfolds into its lists and opens one', (
    tester,
  ) async {
    await kit.show(tester, const [], fresh: true);
    final area = kit.fake.areas.single.id;
    await kit.fake.addRepositories(
      area: area,
      repositories: const [watershedRepository],
    );
    await tester.pumpAndSettle();
    expectNone(inSidebar('Pull requests'));

    await tap(tester, inSidebar('watershed'));
    expectOne(inSidebar('Pull requests'));
    expectOne(inSidebar('Issues'));
    expectOne(inSidebar('Branches'));

    await tap(tester, inSidebar('Issues'));
    expect(kit.workspace.open.value?.list, BridgeSourceList.issues);
    expectOne(find.byKey(const Key('refresh')));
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
    final [source] = await kit.fake.addRepositories(
      area: area,
      repositories: const [watershedRepository],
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
    await key(tester, LogicalKeyboardKey.escape);

    await tap(tester, inside(row, find.byTooltip('More actions')));
    await tap(tester, find.text('Read through'));
    await tap(tester, find.text('Build box'));
    expect(kit.fake.readThroughs[source], 'env-build');

    await tester.tap(inSidebar('watershed'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Remove Source…'));
    await tap(tester, find.widgetWithText(DangerButton, 'Remove Source'));
    expect(kit.fake.sourceList[area], isEmpty);
  });

  testWidgets('Refresh in a repository Source row’s menu re-reads its lists '
      'that are not open', (tester) async {
    final git = FakeGit()..listProblems = ['GitHub is down'];
    final mac = FakeAgentHost(git: git)
      ..gitProjectList = [
        const BridgeHostProject(
          root: '/work/watershed',
          title: 'watershed',
          remoteUrl: 'git@github.com:Open-Equilibrium/watershed.git',
        ),
      ];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await kit.show(tester, const [], fresh: true, session: session);
    final [source] = await kit.fake.addRepositories(
      area: kit.fake.areas.single.id,
      repositories: const [watershedRepository],
    );
    final list = kit.workspace.repositoryLists.of('$source/pullRequests/open')
      ..bind(
        reads: SessionRepositoryReads(session),
        repository: watershedRepository,
        environment: mac.environment,
        onNotFound: () {},
      );
    await tester.runAsync(
      () => list.refresh(
        const RepositoryQuery(list: BridgeSourceList.pullRequests),
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.text('Can’t refresh'));

    git.listProblems = [];
    await tester.tap(inSidebar('watershed'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Refresh'));
    expectNone(find.text('Can’t refresh'));
  });
}
