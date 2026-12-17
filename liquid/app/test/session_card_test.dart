import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/branch_menu.dart';
import 'package:liquid/src/agent/git_actions.dart';
import 'package:liquid/src/agent/session_card_settings.dart';
import 'package:liquid/src/rust/api/details.dart';

import 'card_harness.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  testWidgets('a folder that is not a Git repository shows no branch, Git '
      'actions, changes or repositories in the details', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    await pumpCard(
      tester,
      session: FakeSession()
        ..gitBackend = FakeGit(status: gitStatusOf(repository: false))
        ..repositoryList = [
          BridgeRepository(
            name: 'api',
            repositoryPath: '/p/api',
            cwd: '/p/api',
            isRepository: false,
            changedFiles: 0,
            insertions: 0,
            deletions: 0,
          ),
        ],
      height: 1200,
    );
    expectNone(find.byType(BranchRow));
    expectNone(find.byType(GitActionsControl));
    expectNone(find.byKey(const Key('changes-row')));
    expectNone(find.text('Repositories'));
    expectNone(find.text('Initialize Git'));
  });

  testWidgets('the details card shows Initializing… while Git initializes in '
      'a folder that is not a repository', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    final init = Completer<void>();
    final git = FakeGit(status: gitStatusOf(repository: false))
      ..gates['init'] = init;
    final state = await pumpCard(
      tester,
      session: FakeSession()..gitBackend = git,
      height: 1200,
    );
    unawaited(state.thread.git.value.initialize());
    await tester.pump();
    expectOne(find.text('Initializing…'));

    init.complete();
    await tester.pumpAndSettle();
    expectNone(find.text('Initializing…'));
  });

  testWidgets('a host error keeps Git unavailable only for a thread with a '
      'branch', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    for (final (branch, offered) in [('fix/login', true), (null, false)]) {
      await pumpCard(
        tester,
        session: FakeSession()
          ..gitBackend = (FakeGit()..failures['watch'] = StateError('down')),
        branch: branch,
        height: 1200,
      );
      expect(
        find.text('Git unavailable'),
        offered ? findsOneWidget : findsNothing,
      );
      expectNone(find.byType(GitActionsControl));
    }
  });

  testWidgets('Choose what to show opens the thread details menu, which esc '
      'closes', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    await pumpCard(
      tester,
      session: FakeSession(),
      settings: SessionCardSettings(hidden: CardItem.values.toSet()),
      height: 1200,
    );
    await tester.tap(find.byKey(const Key('choose-rows')));
    await tester.pumpAndSettle();
    expectOne(find.text('Show in thread details'));

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(find.text('Show in thread details'));
  });
}
