import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'repository_kit.dart';

void main() {
  testWidgets(
    'a repository list of 50 pull requests opens and merges a refresh',
    (tester) async {
      final git = FakeGit()
        ..listed = [
          for (var number = 1; number <= 50; number++)
            prOf(number, 'Pull request $number'),
        ];
      final workspace = WorkspaceState(repositoryWorkspace());
      addTearDown(workspace.dispose);
      final session = SessionState(FakeAgentHost());
      addTearDown(session.dispose);
      await tester.binding.setSurfaceSize(const Size(1400, 900));

      final opened = Stopwatch()..start();
      await mountRepositoryList(
        tester,
        workspace,
        session: session,
        reads: FakeReads(git),
      );
      opened.stop();
      expect(find.byKey(const Key('row 1')), findsOneWidget);

      git.listed = [prOf(51, 'Pull request 51'), ...git.listed];
      final refreshed = Stopwatch()..start();
      await tester.tap(find.byKey(const Key('refresh')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('1 new pull request'));
      await tester.pumpAndSettle();
      refreshed.stop();
      expect(find.text('1 new pull request'), findsNothing);
      expect(find.byKey(const Key('row 1')), findsOneWidget);

      debugPrint(
        jsonEncode({
          'workload': 'repository list, 50 pull requests',
          'open_and_render_ms': opened.elapsedMicroseconds / 1000,
          'refresh_merge_ms': refreshed.elapsedMicroseconds / 1000,
          'rows': git.listed.length,
        }),
      );
    },
  );
}
