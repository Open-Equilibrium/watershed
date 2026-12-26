import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/branch_menu.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  late FakeSession session;
  late FakeGit git;
  late SessionState state;

  Future<void> pump(
    WidgetTester tester, {
    FakeGit? checkout,
    List<BridgeTurn> turns = const [],
  }) async {
    git =
        checkout ??
        FakeGit(status: gitStatusOf(branch: 'feature', defaultBranch: false));
    git.refList = [
      refOf('main', isDefault: true),
      refOf('feature', current: true),
      refOf('fix', worktree: '/worktrees/fix'),
      refOf('origin/fix', remote: 'origin'),
    ];
    session = FakeSession()
      ..gitBackend = git
      ..current = snapshotOf(turns: turns)
      ..turnList = turns;
    state = SessionState(FakeAgentHost(session: session, git: git));
    addTearDown(state.dispose);
    await tester.pump();
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(
      tester,
      Scaffold(
        body: Align(
          alignment: .topLeft,
          child: SizedBox(width: 280, child: BranchRow(state: state)),
        ),
      ),
    );
  }

  Future<void> search(WidgetTester tester, String text) async {
    await tester.enterText(find.byKey(const Key('branch-search')), text);
    await tester.pumpAndSettle();
  }

  Future<void> openPicker(WidgetTester tester) =>
      tap(tester, find.byKey(const Key('branch-chevron')));

  testWidgets('the ref picker names each ref, a search narrows it and offers '
      'a new ref, and Enter switches to the first match', (tester) async {
    await pump(tester);
    await openPicker(tester);
    for (final detail in ['current', 'default', 'worktree', 'remote']) {
      expectOne(find.text(detail));
    }
    final name = await copied(tester, () async {
      await tap(tester, find.text('remote'), buttons: kSecondaryButton);
      await tap(tester, find.text('Copy branch name'));
    });
    expect(name, 'origin/fix');
    await search(tester, 'fea');
    expectNone(find.text('main'));
    expectOne(find.text('Create new ref “fea”'));

    await search(tester, 'main');
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(git.calls, ['switch main']);
  });

  testWidgets('the arrows choose a ref, and a new search starts at its first', (
    tester,
  ) async {
    await pump(tester);
    await openPicker(tester);
    await key(tester, .arrowDown);
    await key(tester, .arrowDown);
    await key(tester, .arrowDown);
    await search(tester, 'fi');
    await key(tester, .arrowDown);
    await key(tester, .arrowDown);
    await key(tester, .enter);
    expect(git.calls, ['create fi']);

    await openPicker(tester);
    final late = git.gates['refs'] = Completer<void>();
    await search(tester, 'fix');
    await key(tester, .enter);
    expect(git.calls, ['create fi'], reason: 'the refs shown are not of “fix”');
    late.complete();
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(session.calls, ['branch fix worktree=/worktrees/fix']);
  });

  testWidgets('a remote ref switches to the local branch of its name, and a '
      'ref checked out in a worktree opens that worktree', (tester) async {
    await pump(tester);
    await openPicker(tester);
    await tap(tester, find.text('origin/fix'));
    expect(git.calls, ['switch fix']);

    await openPicker(tester);
    await tap(tester, find.text('fix'));
    expect(session.calls, ['branch fix worktree=/worktrees/fix']);
  });

  testWidgets('a switch with uncommitted changes asks first, and Cancel keeps '
      'the branch', (tester) async {
    await pump(tester);
    git.change(
      gitStatusOf(
        branch: 'feature',
        defaultBranch: false,
        changes: [fileOf('a.dart')],
      ),
    );
    await tester.pumpAndSettle();
    await openPicker(tester);
    await tap(tester, find.text('main'));
    expectOne(find.text('Switch to main?'));
    await tap(tester, find.widgetWithText(SecondaryButton, 'Cancel'));
    expect(git.calls, isEmpty);
    await openPicker(tester);
    await tap(tester, find.text('main'));
    await tap(tester, find.widgetWithText(PrimaryButton, 'Switch branch'));
    expect(git.calls, ['switch main']);
  });

  testWidgets('a turn that starts before a ref is chosen or its switch is '
      'confirmed keeps the branch', (tester) async {
    await pump(tester);
    await openPicker(tester);
    state.thread.status.value = RunStatus.running;
    await tap(tester, find.text('fix'));
    expect(session.calls, isEmpty);

    for (final query in ['main', 'new']) {
      await pump(
        tester,
        checkout: FakeGit(
          status: gitStatusOf(branch: 'feature', changes: [fileOf('a.dart')]),
        ),
      );
      await openPicker(tester);
      await search(tester, query);
      await tester.sendKeyEvent(.enter);
      await tester.pumpAndSettle();
      expectOne(find.text('Switch to $query?'));
      state.thread.status.value = RunStatus.running;
      await tap(tester, find.widgetWithText(PrimaryButton, 'Switch branch'));
      expect(git.calls, isEmpty, reason: query);
    }
  });

  testWidgets('a new name creates and checks out a ref, its spaces made '
      'dashes; Git refusing it says why', (tester) async {
    await pump(tester);
    await openPicker(tester);
    await search(tester, 'new feature');
    await tap(tester, find.text('Create new ref “new-feature”'));
    expect(git.calls, ['create new-feature']);

    await openPicker(tester);
    await search(tester, 'taken');
    git.refError = Exception('ref exists');
    await tap(tester, find.text('Create new ref “taken”'));
    expect(
      state.notice.value?.text,
      contains('Failed to create and switch ref.'),
    );
  });

  testWidgets('a ref list Git cannot read says so and closes the '
      'picker', (tester) async {
    await pump(tester);
    git.refError = Exception('busy');
    await openPicker(tester);
    expect(state.notice.value?.text, contains('Could not list the refs:'));
    expectNone(find.byKey(const Key('branch-search')));
  });
}
