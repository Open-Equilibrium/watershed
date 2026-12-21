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

  testWidgets('the Thread column names only threads of the Source’s own '
      'repository', (tester) async {
    final git = FakeGit()
      ..listed = [prOf(12, 'Fix login'), prOf(13, 'Add export')];
    final mac = FakeAgentHost(git: git)
      ..gitProjectList = const [
        _watershedProject,
        BridgeHostProject(
          root: '/work/watershed-two',
          title: 'watershed-two',
          remoteUrl: 'git@github.com:open-equilibrium/Watershed.git',
        ),
        BridgeHostProject(
          root: '/work/api',
          title: 'api',
          remoteUrl: 'https://github.com/acme/api.git',
        ),
      ]
      ..threadList = [
        threadOf('other', title: 'Another repository', branch: 'branch-12'),
        threadOf('same', title: 'A second checkout', branch: 'branch-13'),
      ]
      ..threadRoots = {'other': '/work/api', 'same': '/work/watershed-two'};
    final session = SessionState(mac);
    addTearDown(session.dispose);
    final workspace = WorkspaceState(repositoryWorkspace());
    addTearDown(workspace.dispose);
    await mountRepositoryList(tester, workspace, session: session);

    expect(find.text('A second checkout'), findsOneWidget);
    expect(find.text('Another repository'), findsNothing);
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
