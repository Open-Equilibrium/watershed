import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/github_notice.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/section/section_links.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'capabilities_host_fake.dart';
import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'repository_kit.dart';

FakeWorkspace _workspace() => repositoryWorkspace(
  tabs: [
    sourceTabOf('open', BridgeSourceList.pullRequests, 'Open'),
    sourceTabOf('reviewing', BridgeSourceList.pullRequests, 'Reviewing'),
    sourceTabOf('closed', BridgeSourceList.pullRequests, 'Closed'),
  ],
);

Future<void> _mount(
  WidgetTester tester,
  WorkspaceState workspace, {
  String? tab,
}) async {
  final session = SessionState(FakeAgentHost());
  addTearDown(session.dispose);
  await mountRepositoryList(
    tester,
    workspace,
    session: session,
    reads: FakeReads(FakeGit(), hasCheckout: false),
    open: OpenPage.repository(
      repositoryArea,
      repositorySource,
      BridgeSourceList.pullRequests,
      tab: tab,
    ),
  );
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
    await _mount(tester, workspace);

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
    await _mount(tester, workspace, tab: 'closed');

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
    await _mount(tester, workspace);

    await _mount(tester, workspace, tab: 'closed');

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
        repositorySource,
        BridgeSourceList.pullRequests,
        'closed',
      ),
      isTrue,
    );

    final open = workspace.open.value!;
    expect(
      (open.area, open.source, open.list, open.tab),
      (
        repositoryArea,
        repositorySource,
        BridgeSourceList.pullRequests,
        'closed',
      ),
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
