import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/section/section_links.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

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
}
