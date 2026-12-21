import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/command_center.dart';
import 'package:liquid/src/workspace/repository_rows.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'repository_kit.dart';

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
        prOf(212, 'Fix login timeout'),
        prOf(218, 'Rate limit headers'),
      ];
    reads = FakeReads(git);
    fake = repositoryWorkspace();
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
    expect(open?.source, repositorySource);
    expect(open?.list, BridgeSourceList.pullRequests);
    expect(open?.peek?.key, isNotNull);
    expect(open?.peek?.title, 'Rate limit headers');
    expect(listed(), ['list all all 218']);
  });

  testWidgets('a repository Source found by its name opens its Pull requests '
      'list, never the local-file Source page', (tester) async {
    await mount(tester);
    await type(tester, 'watershed');
    await tester.pumpAndSettle();

    await tester.tap(find.text('watershed').last);
    await tester.pumpAndSettle();

    final open = workspace.open.value;
    expect(open?.source, repositorySource);
    expect(open?.list, BridgeSourceList.pullRequests);
  });

  testWidgets('a title is found among the rows already read, without asking '
      'GitHub', (tester) async {
    final list =
        workspace.repositoryLists.of('$repositorySource/pullRequests/open')
          ..bind(
            reads: reads,
            repository: watershedRepository,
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
    fake.sourceList[repositoryArea] = [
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
    fake.readThroughs[repositorySource] = 'env-build';
    await mount(tester);
    await type(tester, '#218');
    await tester.pumpAndSettle();

    expect(reads.checkedAt, isNotEmpty);
    expect(reads.checkedAt.toSet(), {'env-build'});
  });
}
