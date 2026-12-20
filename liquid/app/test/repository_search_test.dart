import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/command_center.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'repository_list_test.dart' show FakeReads;

const _area = 'area-1';
const _sourceId = 'source-1';

BridgePullRequestSummary _pr(int number, String title) =>
    BridgePullRequestSummary(
      number: number,
      title: title,
      url: 'https://github.com/Open-Equilibrium/watershed/pull/$number',
      state: 'open',
      draft: false,
      base: 'main',
      head: 'branch-$number',
      author: 'octo',
      updated: '2026-11-16T10:00:00.000Z',
      checksState: 'passing',
      reviewDecision: 'approved',
    );

void main() {
  late FakeGit git;
  late FakeReads reads;
  late FakeWorkspace fake;
  late WorkspaceState workspace;

  setUp(() async {
    git = FakeGit()
      ..listed = [
        _pr(212, 'Fix login timeout'),
        _pr(218, 'Rate limit headers'),
      ];
    reads = FakeReads(git);
    fake = FakeWorkspace()
      ..areas.add(const BridgeArea(id: _area, name: 'Library'))
      ..sourceList[_area] = const [
        BridgeSource(
          id: _sourceId,
          name: 'watershed',
          kind: BridgeSourceKind.repository,
          repository: BridgeSourceRepository(
            owner: 'Open-Equilibrium',
            name: 'watershed',
          ),
          protected: false,
        ),
      ];
    workspace = WorkspaceState(fake);
  });

  testWidgets('a pull request of a repository Source is found by its number '
      'under the Source’s name and opens it in that Source’s Pull requests '
      'list', (tester) async {
    workspace.open.value = await workspace.start(show: false);
    await tester.binding.setSurfaceSize(const Size(1200, 800));
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Scaffold(
          body: CommandCenter(
            state: workspace,
            reads: reads,
            onClose: () {},
            onNewPage: () {},
            onSettings: () {},
            onAutomations: () {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), '#218');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();

    expect(find.text('watershed'), findsOneWidget);
    expect(find.text('Fix login timeout'), findsNothing);
    await tester.tap(find.text('Rate limit headers'));
    await tester.pumpAndSettle();

    final open = workspace.open.value;
    expect(open?.source, _sourceId);
    expect(open?.list, BridgeSourceList.pullRequests);
    expect(open?.peek?.key, isNotNull);
    expect(open?.peek?.title, 'Rate limit headers');
  });

  testWidgets('the search reads each repository Source through its Read '
      'through host', (tester) async {
    fake.readThroughs[_sourceId] = 'env-build';
    workspace.open.value = await workspace.start(show: false);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Scaffold(
          body: CommandCenter(
            state: workspace,
            reads: reads,
            onClose: () {},
            onNewPage: () {},
            onSettings: () {},
            onAutomations: () {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), '#218');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();

    expect(reads.checkedAt, isNotEmpty);
    expect(reads.checkedAt.toSet(), {'env-build'});
  });
}
