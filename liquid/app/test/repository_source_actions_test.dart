import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/repository_source_actions.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'repository_kit.dart';
import 'steps_kit.dart';

const _brandRepository = BridgeSourceRepository(
  owner: 'studio-north',
  name: 'brand',
);

const _brand = GitHubRepository(
  nameWithOwner: 'studio-north/brand',
  url: 'https://github.com/studio-north/brand',
  sshUrl: 'git@github.com:studio-north/brand.git',
  renamed: false,
);

void main() {
  late CoreRepository core;
  late WorkspaceState workspace;
  late FakeAgentHost host;
  late SessionState session;

  setUp(() {
    core = CoreRepository();
    workspace = WorkspaceState(core.bridge);
    host = FakeAgentHost()
      ..lookups['studio-north/brand'] = const GitHubRepositoryLookup(
        repository: _brand,
      );
    session = SessionState(host);
  });

  Future<void> mount(
    WidgetTester tester,
    Future<void> Function(BuildContext context) action,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 800));
    await showAlone(
      tester,
      Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () => action(context),
            child: const Text('Start'),
          ),
        ),
      ),
    );
    await tap(tester, find.text('Start'));
  }

  Future<void> chooseBrand(WidgetTester tester) async {
    await mount(tester, (context) async {
      await changeRepositoryOf(
        context,
        sessions: session,
        workspace: workspace,
        open: core.page(),
      );
    });
    await tester.enterText(find.byType(TextField), 'studio-north/brand');
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Change repository'));
  }

  testWidgets('a Source without a Read through host changes repository', (
    tester,
  ) async {
    await chooseBrand(tester);
    expect(core.sourcesOf(core.area).single.repository, _brandRepository);
    expect(core.readThroughOf(core.source), isNull);
  });

  testWidgets('Change repository… reads through a host with a checkout of '
      'the new repository when the current one has none', (tester) async {
    await session.addHost(
      'ws://build.local:3774',
      FakeAgentHost()
        ..environment = 'env-build'
        ..hostName = 'Build box'
        ..gitProjectList = const [
          HostProject(
            root: '/work/brand',
            title: 'brand',
            remoteUrl: 'git@github.com:studio-north/brand.git',
          ),
        ],
    );
    await core.bridge.setReadThrough(
      sourceId: core.source,
      host: host.environment,
    );
    await chooseBrand(tester);

    expect(core.sourcesOf(core.area).single.repository, _brandRepository);
    expect(core.readThroughOf(core.source), 'env-build');
  });

  testWidgets('moving a repository Source to Trash drops its cached rows', (
    tester,
  ) async {
    await workspace.start(show: false);
    final before = workspace.repositoryLists.of('${core.source}/pulls/open');
    await mount(
      tester,
      (context) => removeRepositorySource(context, workspace, core.page()),
    );
    expect(core.sourcesOf(core.area), isEmpty);
    expect(
      identical(
        workspace.repositoryLists.of('${core.source}/pulls/open'),
        before,
      ),
      isFalse,
    );
  });

  testWidgets('Change repository… looks it up on the Read through host', (
    tester,
  ) async {
    host.lookups.clear();
    final build = FakeAgentHost()
      ..environment = 'env-build'
      ..lookups['studio-north/brand'] = const GitHubRepositoryLookup(
        repository: _brand,
      );
    await session.addHost('ws://build.local:3774', build);
    await core.bridge.setReadThrough(sourceId: core.source, host: 'env-build');
    await chooseBrand(tester);
    expect(core.sourcesOf(core.area).single.repository, _brandRepository);
  });
}
