import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/command_center.dart';
import 'package:liquid/src/workspace/repository_rows.dart';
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

BridgeSource _sourceOf(String id) => BridgeSource(
  id: id,
  name: id,
  kind: BridgeSourceKind.repository,
  repository: BridgeSourceRepository(owner: 'Open-Equilibrium', name: id),
  protected: false,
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

  Future<void> mount(WidgetTester tester) async {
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
  }

  Future<void> type(WidgetTester tester, String text) async {
    await tester.enterText(find.byType(TextField), text);
    await tester.pump(const Duration(milliseconds: 300));
  }

  Iterable<String> listed() => git.calls.where(
    (call) => call.startsWith('list') || call.startsWith('issues'),
  );

  testWidgets('a pull request of a repository Source is found by its number '
      'under the Source’s name and opens it in that Source’s Pull requests '
      'list', (tester) async {
    await mount(tester);
    await type(tester, '#218');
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
    expect(listed(), ['list all all 218']);
  });

  testWidgets('a title is found among the rows already read, without asking '
      'GitHub', (tester) async {
    final list = workspace.repositoryLists.of('$_sourceId/pullRequests/open')
      ..bind(
        reads: reads,
        repository: fake.sourceList[_area]!.single.repository!,
        environment: 'env-mac',
        onNotFound: () {},
      );
    await list.refresh(
      const RepositoryQuery(list: BridgeSourceList.pullRequests),
    );
    git.calls.clear();
    await mount(tester);
    await type(tester, 'rate limit');
    await tester.pumpAndSettle();

    expect(find.text('Rate limit headers'), findsOneWidget);
    expect(listed(), isEmpty);
  });

  testWidgets('a number search stops when the text changes or the Command '
      'Center closes', (tester) async {
    fake.sourceList[_area] = [
      _sourceOf('api'),
      _sourceOf('web'),
      _sourceOf('docs'),
    ];
    await mount(tester);
    final gate = reads.checkoutGate = Completer<void>();
    await type(tester, '#218');
    await type(tester, '#219');
    gate.complete();
    reads.checkoutGate = null;
    await tester.pumpAndSettle();
    expect(listed().where((call) => call.endsWith('218')), hasLength(1));

    final closing = reads.checkoutGate = Completer<void>();
    await type(tester, '#220');
    await tester.pumpWidget(const SizedBox());
    closing.complete();
    await tester.pumpAndSettle();
    expect(listed().where((call) => call.endsWith('220')), hasLength(1));
  });

  testWidgets('the search reads each repository Source through its Read '
      'through host', (tester) async {
    fake.readThroughs[_sourceId] = 'env-build';
    await mount(tester);
    await type(tester, '#218');
    await tester.pumpAndSettle();

    expect(reads.checkedAt, isNotEmpty);
    expect(reads.checkedAt.toSet(), {'env-build'});
  });
}
