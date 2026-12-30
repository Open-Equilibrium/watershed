import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'repository_kit.dart';

const _watershedProject = HostProject(
  root: '/work/watershed',
  title: 'watershed',
  remoteUrl: 'https://github.com/Open-Equilibrium/watershed.git',
);

void main() {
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

    expectOne(find.text('Build pull request'));
    expectNone(find.text('Mac pull request'));
    expect(macGit.calls, isEmpty);
    expectNone(find.text('Another repository'));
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
