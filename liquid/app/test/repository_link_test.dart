import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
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
import 'focus_kit.dart';
import 'repository_kit.dart';

CoreRepository _repository() => CoreRepository(
  tabs: [
    sourceTabOf(.pullRequests, 'Open'),
    sourceTabOf(.pullRequests, 'Reviewing'),
    sourceTabOf(.pullRequests, 'Closed'),
  ],
);

Future<void> _mount(
  WidgetTester tester,
  WorkspaceState workspace,
  OpenPage open,
) async {
  final session = SessionState(FakeAgentHost());
  addTearDown(session.dispose);
  await mountRepositoryList(
    tester,
    workspace,
    open,
    session: session,
    reads: FakeReads(FakeGit(), hasCheckout: false),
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

  testWidgets('a link opens its list on its View tab', (tester) async {
    final core = _repository();
    final workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    await _mount(tester, workspace, core.page(tab: core.tab('Closed')));

    final closed = tester.widget<Text>(
      inside(
        find.byKey(Key('view ${core.tab('Closed')}')),
        find.text('Closed'),
      ),
    );
    expect(closed.style?.fontWeight, WsMetrics.fwMedium);

    await workspace.start(show: false);
    await tester.pumpAndSettle();
    workspace.openSourceTab(core.source, .pullRequests, core.tab('Closed'));
    expect(workspace.open.value?.tab, core.tab('Closed'));
  });

  testWidgets('a link to another View tab of the open list selects that tab', (
    tester,
  ) async {
    final core = _repository();
    final workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    await _mount(tester, workspace, core.page());

    await _mount(tester, workspace, core.page(tab: core.tab('Closed')));

    FontWeight? weight(String name) => tester
        .widget<Text>(
          inside(find.byKey(Key('view ${core.tab(name)}')), find.text(name)),
        )
        .style
        ?.fontWeight;
    expect(weight('Closed'), WsMetrics.fwMedium);
    expect(weight('Open'), isNot(WsMetrics.fwMedium));

    final link = await copied(tester, () async {
      await tap(
        tester,
        find.byKey(Key('view ${core.tab('Reviewing')}')),
        buttons: kSecondaryMouseButton,
      );
      await tap(tester, find.text('Copy link'));
    });
    final at = '${core.source}/pulls/${core.tab('Reviewing')}';
    expect(link, '[Reviewing](liquid://source/$at)');
  });

  testWidgets('a host without a GitHub login gets a notice under the page', (
    tester,
  ) async {
    final links = FakeHostLinks()
      ..githubStatuses[build] = const BridgeGitHubStatus(state: .cliMissing)
      ..githubStatuses[laptop] = const BridgeGitHubStatus(state: .signedOut);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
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

    expectOne(
      find.text(
        'Build box can’t read GitHub links: Install the GitHub CLI (gh) on Build box.',
      ),
    );
    expectOne(
      find.text(
        'Laptop can’t read GitHub links: Sign in with gh auth login on Laptop.',
      ),
    );
    expectNone(find.textContaining('This Mac'));
  });
}
