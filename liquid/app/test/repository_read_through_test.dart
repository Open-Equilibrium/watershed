import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/repository_reads.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'repository_kit.dart';

const _watershedProject = BridgeHostProject(
  root: '/work/watershed',
  title: 'watershed',
  remoteUrl: 'https://github.com/Open-Equilibrium/watershed.git',
);

void main() {
  test('the checkouts repository reads open close with the session', () async {
    final git = FakeGit();
    final session = SessionState(FakeAgentHost());
    await session.addHost(
      'ws://build.local:3774',
      FakeAgentHost(git: git)
        ..environment = 'env-build'
        ..gitProjectList = [_watershedProject],
    );
    final checkout = await SessionRepositoryReads(session)
        .checkout(watershedRepository, 'env-build');
    expect(checkout?.root, '/work/watershed');
    await session.dispose();
    expect(git.closed, isTrue);
  });

  testWidgets('a Source reads from the agent host of its Read through host', (
    tester,
  ) async {
    final macGit = FakeGit()..listed = [prOf(212, 'Mac pull request')];
    final buildGit = FakeGit()..listed = [prOf(218, 'Build pull request')];
    final mac = FakeAgentHost(git: macGit)
      ..gitProjectList = [_watershedProject];
    final build = FakeAgentHost(git: buildGit)
      ..environment = 'env-build'
      ..hostName = 'Build box'
      ..gitProjectList = [_watershedProject];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await session.addHost('ws://build.local:3774', build);

    final fake = repositoryWorkspace(readThrough: 'env-build');
    final workspace = WorkspaceState(fake);
    addTearDown(workspace.dispose);
    await mountRepositoryList(tester, workspace, session: session);

    expect(find.text('Build pull request'), findsOneWidget);
    expect(find.text('Mac pull request'), findsNothing);
    expect(macGit.calls, isEmpty);
  });

  testWidgets('a Read through host without a checkout offers to read through '
      'a host that has one', (tester) async {
    final macGit = FakeGit()..listed = [prOf(212, 'Mac pull request')];
    final mac = FakeAgentHost(git: macGit)
      ..gitProjectList = [_watershedProject];
    final build = FakeAgentHost()
      ..environment = 'env-build'
      ..hostName = 'Build box'
      ..gitProjectList = [];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await session.addHost('ws://build.local:3774', build);
    final fake = repositoryWorkspace(readThrough: 'env-build');
    final workspace = WorkspaceState(fake);
    addTearDown(workspace.dispose);
    await mountRepositoryList(tester, workspace, session: session);

    expect(find.textContaining('No checkout here'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Read through This Mac'));
    await tester.pumpAndSettle();

    expect(fake.readThroughs[repositorySource], 'env-fake');
    expect(find.text('Mac pull request'), findsOneWidget);
    expect(find.textContaining('No checkout here'), findsNothing);
  });
}
