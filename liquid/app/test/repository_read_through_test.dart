import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'repository_kit.dart';
import 'steps_kit.dart';

const _watershedProject = HostProject(
  root: '/work/watershed',
  title: 'watershed',
  remoteUrl: 'https://github.com/Open-Equilibrium/watershed.git',
);

void main() {
  testWidgets('a renamed Source still lists through the old clone', (
    tester,
  ) async {
    final git = FakeGit()..listed = [prOf(212, 'Fix login timeout')];
    final host = FakeAgentHost(git: git)
      ..gitProjectList = [_watershedProject]
      ..lookups['Open-Equilibrium/watershed'] = const GitHubRepositoryLookup(
        repository: GitHubRepository(
          nameWithOwner: 'Open-Equilibrium/tools',
          url: 'https://github.com/Open-Equilibrium/tools',
          sshUrl: 'git@github.com:Open-Equilibrium/tools.git',
          renamed: true,
        ),
      );
    final session = SessionState(host);
    addTearDown(session.dispose);
    const address = 'ws://build.local:3774';
    final updated = FakeAgentHost()
      ..environment = 'env-build'
      ..lookups.addAll(host.lookups)
      ..gitProjectList = const [
        HostProject(
          root: '/work/tools',
          title: 'tools',
          remoteUrl: 'git@github.com:Open-Equilibrium/tools.git',
        ),
      ];
    await session.addHost(address, updated);
    final core = CoreRepository();
    final workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    await mountRepositoryList(tester, workspace, core.page(), session: session);
    expect(host.calls, contains('lookup Open-Equilibrium/watershed'));
    expectTexts(['Fix login timeout']);
    final source = core.sourcesOf(core.area).single;
    final checkout = await session.repositoryPages.repository(
      source.repository!,
      address,
    );
    expect(checkout?.root, '/work/tools');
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
      ..gitProjectList = [_watershedProject]
      ..threadList = [
        threadOf('other', title: 'Another repository', branch: 'branch-218'),
      ];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await session.addHost('ws://build.local:3774', build);

    final core = CoreRepository(readThrough: 'env-build');
    final workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    await mountRepositoryList(tester, workspace, core.page(), session: session);

    expectTexts(['Build pull request'], none: ['Mac pull request']);
    expect(macGit.calls, isEmpty);
    expectNone(find.text('Another repository'));
  });

  testWidgets('a Source opened before its host connects reads once it does', (
    tester,
  ) async {
    final session = SessionState(FakeAgentHost());
    addTearDown(session.dispose);
    final core = CoreRepository(readThrough: 'env-build');
    final workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    await mountRepositoryList(tester, workspace, core.page(), session: session);
    await session.addHost(
      'ws://build.local:3774',
      FakeAgentHost(git: FakeGit()..listed = [prOf(218, 'Build pull request')])
        ..environment = 'env-build'
        ..gitProjectList = [_watershedProject],
    );
    await tester.pumpAndSettle();
    expectTexts(['Build pull request']);
  });

  testWidgets('a Read through host without a checkout offers one that has '
      'it', (tester) async {
    final session = SessionState(
      FakeAgentHost()..gitProjectList = [_watershedProject],
    );
    addTearDown(session.dispose);
    await session.addHost(
      'ws://build.local:3774',
      FakeAgentHost()
        ..environment = 'env-build'
        ..gitProjectList = [],
    );
    final core = CoreRepository(readThrough: 'env-build');
    final workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    await mountRepositoryList(tester, workspace, core.page(), session: session);
    await tap(tester, find.text('Read through This Mac'));
    expect(core.readThroughOf(core.source), 'env-fake');
  });
}
