import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/branch_menu.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  late FakeSession session;
  late FakeGit git;
  late SessionState state;

  Future<void> pump(WidgetTester tester) async {
    git = FakeGit(status: gitStatusOf(branch: 'feature', defaultBranch: false));
    git.refList = [
      refOf('main', isDefault: true),
      refOf('upstream/main', remote: 'upstream'),
      refOf('feature', current: true),
      refOf('fix', worktree: '/worktrees/fix'),
      refOf('origin/fix', remote: 'origin'),
    ];
    session = FakeSession()
      ..gitBackend = git
      ..current = snapshotOf();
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

  Future<void> openPicker(WidgetTester tester) =>
      tap(tester, find.byKey(const Key('branch-chevron')));

  testWidgets('choosing upstream/main never silently switches to local main', (
    tester,
  ) async {
    await pump(tester);
    await openPicker(tester);
    await tap(tester, find.text('upstream/main'));
    expect(git.calls, isEmpty);
    expect(session.calls, isEmpty);
    expect(state.notice.value?.text, contains('upstream/main'));
  });

  testWidgets('a remote ref switches to the local branch of its name, and a '
      'ref checked out in a worktree opens that worktree', (tester) async {
    await pump(tester);
    await openPicker(tester);
    await tap(tester, find.text('origin/fix'));
    expect(git.calls, ['switch fix']);

    await openPicker(tester);
    await tester.enterText(find.byKey(const Key('branch-search')), 'taken');
    await tester.pumpAndSettle();
    git.refError = Exception('ref exists');
    await tap(tester, find.text('Create new ref “taken”'));
    expect(state.notice.value, isNotNull);
    git.refError = null;
    expect(session.calls, ['branch fix worktree=null']);
    await openPicker(tester);
    await tester.enterText(find.byKey(const Key('branch-search')), 'fresh');
    await tester.pumpAndSettle();
    await tap(tester, find.text('Create new ref “fresh”'));

    await openPicker(tester);
    await tap(tester, find.text('fix'));
    expect(session.calls, [
      'branch fix worktree=null',
      'branch fresh worktree=null',
      'branch fix worktree=/worktrees/fix',
    ]);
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

    await openPicker(tester);
    await tester.enterText(find.byKey(const Key('branch-search')), 'main');
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expectOne(find.text('Switch to main?'));
    state.thread.status.value = RunStatus.running;
    await tap(tester, find.widgetWithText(PrimaryButton, 'Switch branch'));
    expect(git.calls, ['switch main']);
  });

  testWidgets('Enter on the current ref never switches to a similar one', (
    tester,
  ) async {
    await pump(tester);
    git.refList = [refOf('feature', current: true), refOf('feature-next')];
    await openPicker(tester);
    await tester.enterText(find.byKey(const Key('branch-search')), 'feature');
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(git.calls, isEmpty);
    expectNone(find.byKey(const Key('branch-search')));
  });

  testWidgets('a switch refuses unseen changes', (tester) async {
    await pump(tester);
    await openPicker(tester);
    git.current = gitStatusOf(
      branch: 'feature',
      defaultBranch: false,
      changes: [fileOf('late')],
    );
    await tap(tester, find.text('main'));
    expect(git.calls, isEmpty);
    await tap(tester, find.text('Switch branch'));
    expect(git.calls, ['switch main']);
  });
}
