import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/github_notice.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/repository_list.dart';
import 'package:liquid/src/workspace/repository_rows.dart';
import 'package:liquid/src/workspace/section/section_links.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'capabilities_host_fake.dart';
import 'fake_backend.dart';
import 'fake_workspace.dart';

const _area = 'area-1';
const _sourceId = 'source-1';
const _repository = BridgeSourceRepository(
  owner: 'Open-Equilibrium',
  name: 'watershed',
);

BridgeSourceTab _tab(String id, BridgeSourceList list, String name) =>
    BridgeSourceTab(
      id: id,
      list: list,
      name: name,
      setup: const BridgeSourceTabSetup(filters: [], hidden: [], order: []),
    );

class _Reads implements RepositoryReads {
  @override
  String? get threadsEnvironment => 'env-mac';

  @override
  bool connected(String? environment) => true;

  @override
  String hostName(String? environment) => 'This Mac';

  @override
  String? addressOf(String? environment) => null;

  @override
  Future<RepositoryCheckout?> checkout(
    BridgeSourceRepository repository,
    String? environment,
  ) async => null;

  @override
  Future<BridgeGitHubRepositoryLookup> lookup(
    BridgeSourceRepository repository,
    String? environment,
  ) async => const BridgeGitHubRepositoryLookup();

  @override
  Future<BridgeGitHubStatus> githubStatus(String? environment) async =>
      const BridgeGitHubStatus(
        state: BridgeGitHubState.signedIn,
        login: 'akim',
      );

  @override
  Future<List<BridgeHostThread>> threads(String? environment) async => const [];
}

FakeWorkspace _workspace() => FakeWorkspace()
  ..areas.add(const BridgeArea(id: _area, name: 'Home'))
  ..pages[_area] = []
  ..sourceList[_area] = const [
    BridgeSource(
      id: _sourceId,
      name: 'watershed',
      kind: BridgeSourceKind.repository,
      repository: _repository,
      protected: false,
    ),
  ]
  ..sourceTabList[_sourceId] = [
    _tab('open', BridgeSourceList.pullRequests, 'Open'),
    _tab('reviewing', BridgeSourceList.pullRequests, 'Reviewing'),
    _tab('closed', BridgeSourceList.pullRequests, 'Closed'),
  ];

Future<void> _mount(
  WidgetTester tester,
  WorkspaceState workspace, {
  required OpenPage open,
}) async {
  await tester.binding.setSurfaceSize(const Size(1400, 900));
  final session = SessionState(FakeAgentHost());
  addTearDown(session.dispose);
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(Brightness.light),
      home: Scaffold(
        body: RepositoryListPage(
          state: workspace,
          open: open,
          session: session,
          reads: _Reads(),
          onChangeRepository: () {},
          onRemoveSource: () {},
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  test('a liquid://source link names its Source, list and View tab', () {
    expect(sourceReference('liquid://source/source-1/pulls/closed'), (
      source: 'source-1',
      list: BridgeSourceList.pullRequests,
      tab: 'closed',
    ));
    expect(sourceReference('liquid://source/source-1/branches/with'), (
      source: 'source-1',
      list: BridgeSourceList.branches,
      tab: 'with',
    ));
    expect(sourceReference('liquid://source/source-1/nope/closed'), isNull);
    expect(sourceReference('liquid://source/source-1/pulls'), isNull);
    expect(sourceReference('liquid://page/page-1'), isNull);
  });

  testWidgets('a View tab menu copies a link a Page can paste', (tester) async {
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied = (call.arguments as Map)['text'] as String?;
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    final workspace = WorkspaceState(_workspace());
    addTearDown(workspace.dispose);
    await _mount(
      tester,
      workspace,
      open: OpenPage.repository(
        _area,
        _sourceId,
        BridgeSourceList.pullRequests,
      ),
    );

    await tester.tap(
      find.byKey(const Key('view reviewing')),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Copy link'));
    await tester.pumpAndSettle();

    expect(copied, '[Reviewing](liquid://source/source-1/pulls/reviewing)');
  });

  testWidgets('a link opens its list on its View tab', (tester) async {
    final workspace = WorkspaceState(_workspace());
    addTearDown(workspace.dispose);
    await _mount(
      tester,
      workspace,
      open: OpenPage.repository(
        _area,
        _sourceId,
        BridgeSourceList.pullRequests,
        tab: 'closed',
      ),
    );

    final closed = tester.widget<Text>(
      find.descendant(
        of: find.byKey(const Key('view closed')),
        matching: find.text('Closed'),
      ),
    );
    expect(closed.style?.fontWeight, WsMetrics.fwMedium);
  });

  testWidgets('a link to another View tab of the open list selects that tab', (
    tester,
  ) async {
    final workspace = WorkspaceState(_workspace());
    addTearDown(workspace.dispose);
    await _mount(
      tester,
      workspace,
      open: OpenPage.repository(
        _area,
        _sourceId,
        BridgeSourceList.pullRequests,
      ),
    );

    await _mount(
      tester,
      workspace,
      open: OpenPage.repository(
        _area,
        _sourceId,
        BridgeSourceList.pullRequests,
        tab: 'closed',
      ),
    );

    FontWeight? weight(String key, String name) => tester
        .widget<Text>(
          find.descendant(
            of: find.byKey(Key('view $key')),
            matching: find.text(name),
          ),
        )
        .style
        ?.fontWeight;
    expect(weight('closed', 'Closed'), WsMetrics.fwMedium);
    expect(weight('open', 'Open'), isNot(WsMetrics.fwMedium));
  });

  testWidgets('a Page link to a View tab opens that Source list on the tab', (
    tester,
  ) async {
    final workspace = WorkspaceState(_workspace());
    addTearDown(workspace.dispose);
    await workspace.start(show: false);
    await tester.pumpAndSettle();

    expect(
      workspace.openSourceTab(
        _sourceId,
        BridgeSourceList.pullRequests,
        'closed',
      ),
      isTrue,
    );

    final open = workspace.open.value!;
    expect(
      (open.area, open.source, open.list, open.tab),
      (_area, _sourceId, BridgeSourceList.pullRequests, 'closed'),
    );
  });

  testWidgets('a host without a GitHub login gets a notice under the page', (
    tester,
  ) async {
    final links = FakeHostLinks()
      ..githubStatuses[build] = const BridgeGitHubStatus(
        state: BridgeGitHubState.cliMissing,
      )
      ..githubStatuses[laptop] = const BridgeGitHubStatus(
        state: BridgeGitHubState.signedOut,
      );
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Scaffold(
          body: GithubNotice(
            links: links,
            hosts: const [
              (address: build, name: 'Build box'),
              (address: laptop, name: 'Laptop'),
              (address: null, name: 'This Mac'),
            ],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(
      find.text(
        'Build box can’t read GitHub links: Install the GitHub CLI (gh) on Build box.',
      ),
      findsOneWidget,
    );
    expect(
      find.text(
        'Laptop can’t read GitHub links: Sign in with gh auth login on Laptop.',
      ),
      findsOneWidget,
    );
    expect(find.textContaining('This Mac'), findsNothing);
  });
}
