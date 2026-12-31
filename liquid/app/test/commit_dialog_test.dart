import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/git_actions.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'steps_kit.dart';

Future<({FakeGit git, SessionState state})> openCommit(
  WidgetTester tester,
  List<BridgeFileChange> changes, {
  List<BridgeFileChange> inside = const [],
  bool incomplete = false,
  String? headSha,
}) async {
  final git = FakeGit(
    status: gitStatusOf(
      branch: 'feature',
      defaultBranch: false,
      changes: changes,
      headSha: headSha,
    ),
  );
  git.changes = inside;
  git.incomplete = incomplete;
  final state = SessionState(FakeAgentHost(git: git))
    ..chooseStartRoot(acmeRoot);
  await showAlone(tester, Scaffold(body: GitActionsControl(state: state)));
  await tester.pump();
  await tap(tester, find.byTooltip('Git action options'));
  await tap(tester, find.text('Commit'));
  return (git: git, state: state);
}

void main() {
  testWidgets('a left-out file stays out; none disables', (tester) async {
    final committing = await openCommit(tester, [
      fileOf('a.dart'),
      fileOf('b.dart'),
    ]);
    final git = committing.git;
    final commit = find.widgetWithText(PrimaryButton, 'Commit');
    final branch = find.widgetWithText(SecondaryButton, 'Commit on new branch');
    await tap(tester, find.widgetWithText(GhostButton, 'Edit'));
    await tap(tester, find.byType(Checkbox).first);
    expect(find.text('Excluded'), findsNWidgets(2));
    expect(tester.widget<PrimaryButton>(commit).onPressed, isNull);
    expect(tester.widget<SecondaryButton>(branch).onPressed, isNull);
    await tap(
      tester,
      find.descendant(
        of: around(find.text('b.dart'), find.byType(Row)).first,
        matching: find.byType(Checkbox),
      ),
    );
    expect(find.text('Excluded'), findsOneWidget);
    await tap(tester, find.widgetWithText(GhostButton, 'Done'));
    expect(find.text('(1 of 2)'), findsOneWidget);
    await tap(tester, commit);
    expect(git.calls, ['run commit message=null files=b.dart feature=false']);
    await committing.state.dispose();
  });

  testWidgets(
    'all selected commits only the reviewed paths, including both sides of a rename',
    (tester) async {
      final (:git, :state) = await openCommit(tester, [
        fileOf('old'),
        fileOf('new'),
      ]);
      git.current = gitStatusOf(
        branch: 'feature',
        defaultBranch: false,
        changes: [fileOf('old'), fileOf('new'), fileOf('later')],
      );
      await tap(tester, find.widgetWithText(PrimaryButton, 'Commit'));
      expect(git.calls, [
        'run commit message=null files=old,new feature=false',
      ]);
      expect(git.localRefresh, isTrue);
      await state.dispose();
    },
  );

  testWidgets(
    'a refused commit keeps the message and selection on the reviewed branch',
    (tester) async {
      final (:git, :state) = await openCommit(tester, [
        fileOf('a'),
        fileOf('b'),
      ]);
      addTearDown(state.dispose);
      await tap(tester, find.text('Edit'));
      await tap(tester, find.byType(Checkbox).last);
      await typeInto(tester, find.byType(TextField), 'Keep this');
      git.steps = [progressOf(.failed, 'branch-refusal')];
      git.statuses.add(gitStatusOf(changes: [fileOf('other')]));
      await tester.pump();
      await tap(tester, find.widgetWithText(PrimaryButton, 'Commit'));
      expect(git.expectedBranch, 'feature');
      expectOne(find.textContaining('branch-refusal'));
      expectOne(find.text('Keep this'));
      expect(
        tester.widget<Checkbox>(find.byType(Checkbox).last).value,
        isFalse,
      );
      expect(git.calls, ['run commit message=Keep this files=a feature=false']);
    },
  );

  testWidgets('a new folder commits only the children that were reviewed', (
    tester,
  ) async {
    final (:git, :state) = await openCommit(
      tester,
      [fileOf('new/')],
      inside: [fileOf('new/one')],
    );
    expectOne(find.text('new/one'));
    git.changes = [fileOf('new/one'), fileOf('new/late')];
    await tap(tester, find.widgetWithText(PrimaryButton, 'Commit'));
    expect(git.calls.where((call) => call.startsWith('run ')), isEmpty);
    expectOne(find.text('new/late'));
    await tap(tester, find.widgetWithText(PrimaryButton, 'Commit'));
    expect(
      git.calls.last,
      'run commit message=null files=new/one feature=false',
    );
    await state.dispose();
  });

  testWidgets(
    'a vanished file refreshes the list without losing the message or including additions',
    (tester) async {
      final (:git, :state) = await openCommit(tester, [
        fileOf('gone'),
        fileOf('keep'),
      ]);
      await typeInto(tester, find.byType(TextField), 'Keep this');
      git.current = gitStatusOf(
        branch: 'feature',
        defaultBranch: false,
        changes: [fileOf('keep'), fileOf('later')],
      );
      final commit = find.widgetWithText(PrimaryButton, 'Commit');
      await tap(tester, commit);
      expect(git.calls, isEmpty);
      expectOne(find.textContaining('gone'));
      await tap(tester, commit);
      expect(git.calls, [
        'run commit message=Keep this files=keep feature=false',
      ]);
      await state.dispose();
    },
  );

  testWidgets('a quick commit also requires review of new folder contents', (
    tester,
  ) async {
    final git = FakeGit(status: gitStatusOf(changes: [fileOf('new/')]))
      ..changes = [fileOf('new/one')];
    final state = SessionState(FakeAgentHost(git: git))
      ..chooseStartRoot(acmeRoot);
    await showAlone(tester, Scaffold(body: GitActionsControl(state: state)));
    await tester.pump();
    await tap(tester, find.text('Commit & push'));
    expectOne(find.text('new/one'));
    expect(git.calls.where((call) => call.startsWith('run ')), isEmpty);
    await tap(
      tester,
      find.widgetWithText(PrimaryButton, 'Commit & push to main'),
    );
    expect(
      git.calls.last,
      'run commitPush message=null files=new/one feature=false',
    );
    await state.dispose();
  });

  testWidgets(
    'a folder without individual paths explains the refusal in the dialog',
    (tester) async {
      final (:git, :state) = await openCommit(tester, [fileOf('new/')]);
      expectOne(
        find.descendant(
          of: find.byType(Dialog),
          matching: find.textContaining('new/'),
        ),
      );
      expect(git.calls.where((call) => call.startsWith('run ')), isEmpty);
      await state.dispose();
    },
  );
  for (final incomplete in [false, true]) {
    testWidgets('unlisted folder stays optional (incomplete=$incomplete)', (
      tester,
    ) async {
      final (:git, :state) = await openCommit(
        tester,
        [fileOf('keep'), fileOf('new/')],
        inside: [fileOf(incomplete ? 'new/partial' : 'new')],
        incomplete: incomplete,
      );
      await tap(tester, find.widgetWithText(GhostButton, 'Edit'));
      final folder = find.byType(Checkbox).last;
      final commit = find.widgetWithText(PrimaryButton, 'Commit');
      expect(tester.widget<Checkbox>(folder).value, isFalse);
      await tap(tester, folder);
      await tap(tester, commit);
      expect(git.calls.where((call) => call.startsWith('run ')), isEmpty);
      expectOne(
        inside(find.byType(WarningNotice), find.textContaining('new/')),
      );
      await tap(tester, folder);
      await tap(tester, commit);
      expect(
        git.calls.last,
        'run commit message=null files=keep feature=false',
      );
      await state.dispose();
    });
  }

  testWidgets('a new commit refreshes the same branch and preserves choices', (
    tester,
  ) async {
    final (:git, :state) = await openCommit(tester, [
      fileOf('keep'),
      fileOf('omit'),
    ], headSha: 'first');
    await tap(tester, find.widgetWithText(GhostButton, 'Edit'));
    await tap(tester, find.byType(Checkbox).last);
    await tap(tester, find.widgetWithText(GhostButton, 'Done'));
    await typeInto(tester, find.byType(TextField), 'Keep this');
    git.current = gitStatusOf(
      branch: 'feature',
      defaultBranch: false,
      headSha: 'next',
      changes: [fileOf('keep'), fileOf('omit'), fileOf('later')],
    );
    final commit = find.widgetWithText(PrimaryButton, 'Commit');
    await tap(tester, commit);
    expect(git.calls, isEmpty);
    expectOne(find.byType(WarningNotice));
    expectOne(find.text('later'));
    await tap(tester, commit);
    expect(git.calls, [
      'run commit message=Keep this files=keep feature=false',
    ]);
    await state.dispose();
  });

  for (final operation in ['merge', 'cherry-pick', 'revert']) {
    testWidgets(
      'finishing a $operation requires explicit confirmation of all changes',
      (tester) async {
        final (:git, :state) = await openCommit(tester, [
          fileOf('a'),
          fileOf('b'),
        ]);
        git.steps = [
          progressOf(
            .failed,
            'Cannot commit selected files during a $operation. Commit all files to finish the $operation.',
          ),
        ];
        await typeInto(tester, find.byType(TextField), 'Resolve');
        await tap(tester, find.widgetWithText(PrimaryButton, 'Commit'));
        expect(git.calls.single, contains('files=a,b'));
        expectOne(find.byType(WarningNotice));
        git.steps = [progressOf(.finished, 'Done')];
        await tap(tester, find.text('Finish $operation'));
        expect(
          git.calls.last,
          'run finishOperation message=Resolve files=null feature=false',
        );
        await state.dispose();
      },
    );
  }
}
