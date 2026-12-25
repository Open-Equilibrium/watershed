import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'repository_kit.dart';
import 'shared_state.dart';

void main() {
  testWidgets(
    'a repository list of 50 pull requests opens and merges a refresh',
    (tester) async {
      final git = FakeGit()
        ..listed = [
          for (var number = 1; number <= 50; number++)
            prOf(number, 'Pull request $number'),
        ];
      final core = CoreRepository();
      final workspace = WorkspaceState(core.bridge);
      addTearDown(workspace.dispose);
      final session = SessionState(FakeAgentHost());
      addTearDown(session.dispose);
      await sizeWindow(tester, const Size(1400, 900));

      final opened = Stopwatch()..start();
      await mountRepositoryList(
        tester,
        workspace,
        core.page(),
        session: session,
        reads: FakeReads(git),
      );
      opened.stop();
      expectOne(find.byKey(const Key('row 1')));

      git.listed = [prOf(51, 'Pull request 51'), ...git.listed];
      final refreshed = Stopwatch()..start();
      await tap(tester, find.byKey(const Key('refresh')));
      await tap(tester, find.text('1 new pull request'));
      refreshed.stop();
      expectNone(find.text('1 new pull request'));
      expectOne(find.byKey(const Key('row 1')));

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
