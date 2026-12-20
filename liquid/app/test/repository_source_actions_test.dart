import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/repository_source_actions.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';

const _area = 'area-1';
const _source = BridgeSource(
  id: 'source-1',
  name: 'watershed',
  kind: BridgeSourceKind.repository,
  repository: BridgeSourceRepository(
    owner: 'Open-Equilibrium',
    name: 'watershed',
  ),
  protected: false,
);

const _open = OpenPage.repository(
  _area,
  'source-1',
  BridgeSourceList.pullRequests,
);

const _brand = BridgeGitHubRepository(
  nameWithOwner: 'studio-north/brand',
  url: 'https://github.com/studio-north/brand',
  sshUrl: 'git@github.com:studio-north/brand.git',
  renamed: false,
);

void main() {
  late FakeWorkspace fake;
  late WorkspaceState workspace;
  late FakeAgentHost host;
  late SessionState session;

  setUp(() {
    fake = FakeWorkspace()
      ..areas.add(const BridgeArea(id: _area, name: 'Library'))
      ..sourceList[_area] = const [_source];
    fake.sourceTabList[_source.id] = const [
      BridgeSourceTab(
        id: 'open',
        list: BridgeSourceList.pullRequests,
        name: 'Open',
        setup: BridgeSourceTabSetup(filters: [], hidden: [], order: []),
      ),
    ];
    workspace = WorkspaceState(fake);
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
    await tester.binding.setSurfaceSize(const Size(1200, 800));
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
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
    await tester.tap(find.text('Start'));
    await tester.pumpAndSettle();
  }

  testWidgets('Change repository… finds the typed repository and points the '
      'Source at it', (tester) async {
    await mount(tester, (context) async {
      await changeRepositoryOf(
        context,
        sessions: session,
        workspace: workspace,
        open: _open,
      );
    });
    await tester.enterText(find.byType(TextField), 'studio-north/brand');
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Change repository'));
    await tester.pumpAndSettle();

    expect(fake.repositoryChanges, [
      (
        'source-1',
        const BridgeSourceRepository(owner: 'studio-north', name: 'brand'),
      ),
    ]);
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
    fake.readThroughs[_source.id] = 'env-build';
    await mount(tester, (context) async {
      await changeRepositoryOf(
        context,
        sessions: session,
        workspace: workspace,
        open: _open,
      );
    });
    await tester.enterText(find.byType(TextField), 'studio-north/brand');
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Change repository'));
    await tester.pumpAndSettle();

    expect(fake.repositoryChanges, hasLength(1));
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
    fake.readThroughs[_source.id] = host.environment;
    await mount(tester, (context) async {
      await changeRepositoryOf(
        context,
        sessions: session,
        workspace: workspace,
        open: _open,
      );
    });
    await tester.enterText(find.byType(TextField), 'studio-north/brand');
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Change repository'));
    await tester.pumpAndSettle();

    expect(fake.repositoryChanges, hasLength(1));
    expect(fake.readThroughs[_source.id], 'env-build');
  });

  testWidgets('Change repository… to a repository another Source shows is '
      'Already added and cannot be chosen', (tester) async {
    workspace.areas.value = const [BridgeArea(id: _area, name: 'Library')];
    (workspace.sources(_area) as ValueNotifier<List<BridgeSource>>).value = [
      _source,
      const BridgeSource(
        id: 'source-2',
        name: 'brand',
        kind: BridgeSourceKind.repository,
        repository: BridgeSourceRepository(
          owner: 'studio-north',
          name: 'brand',
        ),
        protected: false,
      ),
    ];
    await mount(tester, (context) async {
      await changeRepositoryOf(
        context,
        sessions: session,
        workspace: workspace,
        open: _open,
      );
    });
    await tester.enterText(find.byType(TextField), 'studio-north/brand');
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();

    expect(find.text('Already added'), findsOneWidget);
    final change = find.widgetWithText(PrimaryButton, 'Change repository');
    expect(tester.widget<PrimaryButton>(change).onPressed, isNull);
  });

  test('a refused Change keeps the open list of the Source working', () async {
    fake.refuseRepositoryChange = 'Already added';
    final list = workspace.repositoryLists.of('source-1/pullRequests/open');
    await workspace.changeRepository(
      'source-1',
      const BridgeSourceRepository(owner: 'studio-north', name: 'brand'),
    );
    expect(
      identical(
        workspace.repositoryLists.of('source-1/pullRequests/open'),
        list,
      ),
      isTrue,
    );
    expect(() => list.addListener(() {}), returnsNormally);
  });

  test('changing Read through drops the Source’s cached lists so the next '
      'read binds to the new host', () async {
    final before = workspace.repositoryLists.of('source-1/pullRequests/open');
    await workspace.setReadThrough('source-1', 'other-host');
    expect(fake.readThroughs['source-1'], 'other-host');
    expect(
      identical(
        workspace.repositoryLists.of('source-1/pullRequests/open'),
        before,
      ),
      isFalse,
    );
  });

  testWidgets('Remove Source… names the rows and View tabs that go, removes '
      'only the link and drops the Source’s cached rows', (tester) async {
    (workspace.sources(_area) as ValueNotifier<List<BridgeSource>>).value = [
      _source,
    ];
    final before = workspace.repositoryLists.of('source-1/pulls/open');
    await mount(tester, (context) async {
      await removeRepositorySource(context, workspace, _open);
    });

    expect(find.textContaining('View tabs'), findsOneWidget);
    expect(find.textContaining('Nothing on GitHub changes'), findsOneWidget);
    await tester.tap(find.text('Remove Source'));
    await tester.pumpAndSettle();

    expect(fake.sourceList[_area], isEmpty);
    expect(
      identical(workspace.repositoryLists.of('source-1/pulls/open'), before),
      isFalse,
    );
  });
}
