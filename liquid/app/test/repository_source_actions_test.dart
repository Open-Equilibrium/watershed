import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/repository_source_actions.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'repository_kit.dart';
import 'shared_state.dart';

const _brandRepository = BridgeSourceRepository(
  owner: 'studio-north',
  name: 'brand',
);

const _brand = BridgeGitHubRepository(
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
      ..lookups['studio-north/brand'] = const BridgeGitHubRepositoryLookup(
        repository: _brand,
      );
    session = SessionState(host);
  });

  Future<void> mount(
    WidgetTester tester,
    Future<void> Function(BuildContext context) action,
  ) async {
    await sizeWindow(tester, const Size(1200, 800));
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => action(context),
              child: const Text('Start'),
            ),
          ),
        ),
      ),
    );
    await tap(tester, find.text('Start'));
  }

  Future<void> chooseBrand(WidgetTester tester, {bool submit = true}) async {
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
    if (submit) await tap(tester, find.text('Change repository'));
  }

  testWidgets('Change repository… finds the typed repository and points the '
      'Source at it', (tester) async {
    await chooseBrand(tester);

    expect(core.sourcesOf(core.area).single.repository, _brandRepository);
  });

  testWidgets('Change repository… looks the repository up through the '
      'Source’s Read through host', (tester) async {
    host.lookups.clear();
    final build = FakeAgentHost()
      ..environment = 'env-build'
      ..hostName = 'Build box'
      ..lookups['studio-north/brand'] = const BridgeGitHubRepositoryLookup(
        repository: _brand,
      );
    await session.addHost('ws://build.local:3774', build);
    await core.bridge.setReadThrough(sourceId: core.source, host: 'env-build');
    await chooseBrand(tester);

    expect(core.sourcesOf(core.area).single.repository, _brandRepository);
  });

  testWidgets('Change repository… reads through a host with a checkout of '
      'the new repository when the current one has none', (tester) async {
    await session.addHost(
      'ws://build.local:3774',
      FakeAgentHost()
        ..environment = 'env-build'
        ..hostName = 'Build box'
        ..gitProjectList = const [
          BridgeHostProject(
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

  testWidgets('Change repository… to a repository another Source shows is '
      'Already added and cannot be chosen', (tester) async {
    core.addRepository(core.area, _brandRepository);
    await workspace.start(show: false);
    await chooseBrand(tester, submit: false);

    expectOne(find.text('Already added'));
    final change = find.widgetWithText(PrimaryButton, 'Change repository');
    expect(tester.widget<PrimaryButton>(change).onPressed, isNull);
  });

  test('a refused Change keeps the open list of the Source working', () async {
    core.addRepository(core.area, _brandRepository);
    final list = workspace.repositoryLists.of(
      '${core.source}/pullRequests/open',
    );
    await workspace.changeRepository(core.source, _brandRepository);
    expect(
      identical(
        workspace.repositoryLists.of('${core.source}/pullRequests/open'),
        list,
      ),
      isTrue,
    );
    expect(() => list.addListener(() {}), returnsNormally);
  });

  test('changing Read through drops the Source’s cached lists so the next '
      'read binds to the new host', () async {
    final before = workspace.repositoryLists.of(
      '${core.source}/pullRequests/open',
    );
    await workspace.setReadThrough(core.source, 'other-host');
    expect(core.readThroughOf(core.source), 'other-host');
    expect(
      identical(
        workspace.repositoryLists.of('${core.source}/pullRequests/open'),
        before,
      ),
      isFalse,
    );
  });

  testWidgets('Remove Source… names the rows and View tabs that go, removes '
      'only the link and drops the Source’s cached rows', (tester) async {
    await workspace.start(show: false);
    final before = workspace.repositoryLists.of('${core.source}/pulls/open');
    Future<void> ask() => mount(tester, (context) async {
      await removeRepositorySource(context, workspace, core.page());
    });

    await ask();
    await tap(tester, find.text('Cancel'));
    expect(core.sourcesOf(core.area), isNot(isEmpty));

    await ask();
    expectOne(find.textContaining('View tabs'));
    expectOne(find.textContaining('Nothing on GitHub changes'));
    await tap(tester, find.text('Remove Source'));

    expect(core.sourcesOf(core.area), isEmpty);
    expect(
      identical(
        workspace.repositoryLists.of('${core.source}/pulls/open'),
        before,
      ),
      isFalse,
    );
  });
}
