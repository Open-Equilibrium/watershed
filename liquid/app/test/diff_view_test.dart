import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/file_selection.dart';
import 'package:liquid/src/agent/shell.dart';

import 'package:liquid/src/diff/revert_dialog.dart';

import 'package:liquid/src/editing/lines.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'steps_kit.dart';

void main() {
  late FakeAgentHost project;

  Future<void> show(
    WidgetTester tester, {
    List<BridgeTurn> turns = const [],
    List<BridgeFileChange> changes = const [],
    Map<String, String> patches = const {},
    FakeSession? session,
  }) async {
    await tester.binding.setSurfaceSize(const Size(1600, 900));
    project = FakeAgentHost(session: session);
    project.session
      ..turnList = turns
      ..changes = changes
      ..patches = patches;
    final state = SessionState(project);
    await tester.pump();
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(tester, AgentShell(state: state));
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyD);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
  }

  Future<void> chooseScope(
    WidgetTester tester,
    String current,
    String name,
  ) async {
    await tapText(tester, current);
    await tap(tester, inside(find.byType(Menu), find.text(name)));
  }

  Finder containing(String text) =>
      find.textContaining(text, findRichText: true);

  final twoTurns = [
    turnOf(1, prompt: 'Add login', files: 1, added: 1),
    turnOf(2, prompt: 'Fix login', files: 1, added: 1),
  ];

  testWidgets('⌘D shows the latest turn, and its file patches', (tester) async {
    await show(
      tester,
      turns: twoTurns,
      changes: [fileOf('a.txt'), fileOf('b.txt')],
      patches: {
        'a.txt': '@@ -1 +1 @@\n-a\n+first file\n',
        'b.txt': '@@ -1 +1 @@\n-b\n+second file\n',
      },
      session: FakeSession()..cut = {'a.txt'},
    );
    expectTextWith('too large');
    expect(find.text('Latest turn'), findsWidgets);
    expectOne(find.text('2 files · +2 −0'));
    expectOne(containing('first file'));
    expectOne(containing('second file'));

    await tester.tap(find.bySemanticsLabel('Close Diff'));
    await tester.pumpAndSettle();
    expectNone(containing('first file'));
  });

  testWidgets('the patch uses the commit its file list was read from', (
    tester,
  ) async {
    final git = FakeGit(status: gitStatusOf(branch: 'feature'))
      ..mergeBase = 'abc'
      ..branchFiles = [fileOf('file.txt')];
    await show(
      tester,
      turns: twoTurns,
      session: FakeSession()..gitBackend = git,
    );
    await chooseScope(tester, 'Latest turn', 'Changes');
    expect(git.calls, contains('patch of file.txt since abc'));
  });

  test(
    'a file of another repository opens only inside the thread’s folder',
    () {
      final thread = SessionState(FakeAgentHost()).thread..root = '/p';
      final file = fileOf('a.txt');
      expect(thread.openablePath(file), 'a.txt');
      expect(thread.openablePath(fileOf('../web/a.txt')), isNull);
      expect(thread.openablePath(fileOf('a.txt', status: .deleted)), isNull);
      Repository at(String cwd) => .new(
        name: 'api',
        repositoryPath: cwd,
        cwd: cwd,
        isRepository: true,
        changedFiles: 1,
        insertions: 1,
        deletions: 0,
      );
      thread.diff.shownRepository = at('/p/api');
      expect(thread.openablePath(file), 'api/a.txt');
      thread.diff.shownRepository = at('/other');
      expect(thread.openablePath(file), isNull);
    },
  );

  const api = Repository(
    name: 'api',
    repositoryPath: '/p/api',
    cwd: '/p/api',
    branch: 'api-work',
    isRepository: true,
    changedFiles: 1,
    insertions: 1,
    deletions: 0,
  );

  testWidgets('the Diff compares another repository the thread changed', (
    tester,
  ) async {
    final session = FakeSession()..repositoryList = [api];
    session.repositoryGits['/p/api'] = FakeGit()
      ..branchFiles = [fileOf('server.txt')];
    await show(tester, turns: twoTurns, session: session);
    await chooseScope(tester, 'Latest turn', 'Changes');
    expectNone(find.text('server.txt'));

    final picker = find.byWidgetPredicate(
      (widget) => widget is MenuButton<Repository?>,
    );
    await tap(tester, picker);
    await tap(tester, inside(find.byType(Menu), find.text('api')));
    expect(find.text('server.txt'), findsWidgets);
    expectOne(find.text('api-work'));

    session.repositoryGits['/p/api']!.branchFiles = [fileOf('fresh.txt')];
    await tap(tester, find.byTooltip('Refresh diff'));
    expect(find.text('fresh.txt'), findsWidgets);
  });

  group('a turn that changed several repositories', () {
    FakeSession changing() => FakeSession()
      ..repositoryList = [api]
      ..repositoryChanges = [
        BridgeDiffSection(
          repositoryPath: '/p/api',
          name: 'api',
          folder: 'services/api',
          files: [fileOf('services/api/server.txt')],
        ),
      ];

    testWidgets('has a Diff in a folder that is no repository itself', (
      tester,
    ) async {
      final session = changing()
        ..gitBackend = FakeGit(status: gitStatusOf(repository: false));
      session.repositoryGits['/p/api'] = FakeGit()
        ..branchFiles = [fileOf('branch.txt')];
      await show(
        tester,
        turns: [turnOf(1, checkpoint: false, repositoriesChanged: true)],
        session: session,
      );
      expect(find.text('services/api/server.txt'), findsWidgets);
      expectNone(find.textContaining('Revert files'));

      await chooseScope(tester, 'Latest turn', 'Changes');
      expect(find.text('branch.txt'), findsWidgets);
      await tap(tester, find.byTooltip('Repository: api'));
      expectNone(inside(find.byType(Menu), find.text('acme-api')));
    });
  });

  testWidgets('a comment is drawn only in the changes and the repository it '
      'was written in', (tester) async {
    const patch = '@@ -1 +1,3 @@\n a\n+b\n+c\n';
    FakeGit gitWithReadme() => FakeGit()
      ..branchFiles = [fileOf('README.md')]
      ..patches = {'README.md': patch};
    final session = FakeSession()
      ..gitBackend = gitWithReadme()
      ..repositoryGits['/p/api'] = gitWithReadme()
      ..repositoryList = [
        Repository(
          name: 'api',
          repositoryPath: '/p/api',
          cwd: '/p/api',
          isRepository: true,
          changedFiles: 1,
          insertions: 1,
          deletions: 0,
        ),
      ];
    await show(
      tester,
      turns: twoTurns,
      changes: [fileOf('README.md')],
      patches: {'README.md': patch},
      session: session,
    );
    final state = tester.widget<AgentShell>(find.byType(AgentShell)).state!;
    state.thread.diff.comments.value = [
      fileReviewComment('README.md', Lines('a\nb\nc'), (
        start: 1,
        end: 3,
      ), 'In file.'),
    ];
    await tester.pumpAndSettle();
    expectNone(find.text('In file.'));

    await chooseScope(tester, 'Latest turn', 'Changes');
    await tap(tester, find.bySemanticsLabel('Comment on line 2'));
    final field = find.byKey(const Key('diff-comment-field'));
    await typeInto(tester, field, 'In this one.');
    await tap(tester, find.text('Comment'));
    expectOne(find.text('In this one.'));
    await tap(tester, find.bySemanticsLabel('Comment on line 3'));
    expectOne(field);

    Future<void> pick(String name) async {
      await tap(
        tester,
        find.byWidgetPredicate((widget) => widget is MenuButton<Repository?>),
      );
      await tap(tester, inside(find.byType(Menu), find.text(name)));
    }

    await typeInto(tester, field, 'Only here');
    await pick('api');
    expectNone(find.text('In this one.'));
    expectNone(field);
    await tap(tester, find.bySemanticsLabel('Comment on line 2'));
    expectNone(find.text('Only here'));
    await typeInto(tester, field, 'In api.');
    await tap(tester, find.text('Comment'));
    expectOne(find.text('In api.'));
    final [_, own, other] = state.thread.diff.comments.value;
    expect(own.sectionId, isNot(other.sectionId));
    expect(other.sectionTitle, endsWith('in api'));

    await chooseScope(tester, 'Changes', 'Latest turn');
    expectNone(find.text('In api.'));
  });

  testWidgets(
    'compare changes against a remote base, search and switch to a local one',
    (tester) async {
      await show(tester, turns: twoTurns);
      project.session.gitBackend
        ..refList = [
          refOf('main', isDefault: true),
          refOf('origin/main', remote: 'origin'),
          refOf('origin/release', remote: 'origin'),
          refOf('develop'),
        ]
        ..change(gitStatusOf(branch: 'feature', branchBase: 'origin/main'));
      await chooseScope(tester, 'Latest turn', 'Changes');
      await tap(tester, find.text('origin/main'));
      expectNone(inside(find.byType(Dialog), find.text('origin/main')));
      expectOne(find.text('remote only'));
      await tap(tester, find.byType(Switch));
      expect(
        project.session.gitBackend.calls,
        contains('files of branch origin/main'),
      );

      await tap(tester, find.text('origin/main'));
      await tester.enterText(find.byType(TextField).last, 'nothing');
      await tester.pumpAndSettle();
      expectNoText('develop');
      await typeInto(tester, find.byType(TextField).last, 'dev');
      await tapText(tester, 'develop');
      expect(
        project.session.gitBackend.calls,
        contains('files of branch develop'),
      );
      expectText('develop');
    },
  );

  testWidgets('a comment on a line keeps the keys typed in it', (tester) async {
    await show(
      tester,
      turns: twoTurns,
      changes: [fileOf('src/a.txt')],
      patches: {'src/a.txt': '@@ -1 +1,2 @@\n a\n+b\n'},
    );
    await tap(tester, find.bySemanticsLabel('Comment on line 2'));
    final field = find.byKey(const Key('diff-comment-field'));
    await typeInto(tester, field, 'two');
    for (final typed in <LogicalKeyboardKey>[.keyW, .keyU, .keyT, .arrowLeft]) {
      await key(tester, typed);
    }
    expectOne(field);
    expectNone(find.byType(Menu));
    expectNone(find.text('Show whitespace changes'));
    expect(textIn(tester, field).controller.selection.baseOffset, 2);
  });

  testWidgets('a draft follows its line and survives a missing target', (
    tester,
  ) async {
    await show(
      tester,
      turns: twoTurns,
      changes: [fileOf('a.txt')],
      patches: {'a.txt': '@@ -1 +1,2 @@\n a\n+b\n'},
    );
    final state = tester.widget<AgentShell>(find.byType(AgentShell)).state!;
    final field = find.byKey(const Key('diff-comment-field'));
    await tap(tester, find.bySemanticsLabel('Comment on line 2'));
    await typeInto(tester, field, 'Keep this');
    for (var i = 0; i < 2; i++) {
      await tester.sendKeyDownEvent(.metaLeft);
      await tester.sendKeyEvent(.keyD);
      await tester.sendKeyUpEvent(.metaLeft);
      await tester.pumpAndSettle();
      if (i == 0) expectNone(field);
    }
    expect(textIn(tester, field).controller.text, 'Keep this');
    Future<void> read(String patch) async {
      project.session.patches = {'a.txt': patch};
      await state.thread.readChanges();
      await tester.pumpAndSettle();
    }

    await read('@@ -1 +1,2 @@\n-a\n+a\n+b\n');
    expectText('Keep this');
    expectNone(find.byKey(const Key('changed line')));
    await read('@@ -1 +1,2 @@\n a\n+c\n');
    expect(textIn(tester, field).controller.text, 'Keep this');
    expectOne(find.byKey(const Key('changed line')));
    await tap(tester, find.bySemanticsLabel('Comment on line 2'));
    expectText('Keep this');
    await tap(tester, find.text('Comment'));
    expect(state.thread.diff.comments.value.single.diff, '+c');
    await read('@@ -1 +1,2 @@\n a\n+b\n');
    expectNone(find.text('Keep this'));
  });

  testWidgets('a comment on lines goes with the next message to the agent', (
    tester,
  ) async {
    await show(
      tester,
      turns: twoTurns,
      changes: [fileOf('a.txt')],
      patches: {'a.txt': '@@ -1 +1,3 @@\n a\n+b\n+c\n'},
    );
    await tester.tap(find.bySemanticsLabel('Comment on line 2'));
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.tap(find.bySemanticsLabel('Comment on line 3'));
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pumpAndSettle();

    await typeInto(
      tester,
      find.byKey(const Key('diff-comment-field')),
      'Rename this.',
    );
    await tester.tap(find.text('Comment'));
    await tester.pumpAndSettle();
    final state = tester.widget<AgentShell>(find.byType(AgentShell)).state!;
    project.session.patches = {'a.txt': '@@ -1 +1,3 @@\n-a\n+a\n+b\n+c\n'};
    await state.thread.readChanges();
    await tester.pumpAndSettle();
    expect(
      tester.getTopLeft(find.text('Rename this.')).dy,
      greaterThan(
        tester.getTopLeft(find.bySemanticsLabel('Comment on line 3')).dy,
      ),
    );
    expect(
      find.text('Rename this.'),
      findsOneWidget,
      reason: 'kept on its lines',
    );
    expect(
      find.text('a.txt +2 to +3'),
      findsOneWidget,
      reason: 'the composer chip',
    );

    await writeIn(tester, find.byKey(const Key('composer')), 'Please fix it');
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Submit message'));
    await tester.pumpAndSettle();

    final sent = project.session.reviewComments.single;
    expect(sent.text, 'Rename this.');
    expect(sent.rangeLabel, '+2 to +3');
    expect(sent.filePath, 'a.txt');
    expect(
      find.text('a.txt +2 to +3'),
      findsNothing,
      reason: 'sent with the message',
    );
  });

  testWidgets('an unsent comment on a line survives a reconnect, returns when '
      'its send fails, and goes with its deleted thread', (tester) async {
    await show(
      tester,
      turns: twoTurns,
      changes: [fileOf('a.txt')],
      patches: {'a.txt': '@@ -1 +1,3 @@\n a\n+b\n+c\n'},
    );
    final state = tester.widget<AgentShell>(find.byType(AgentShell)).state!;
    final chip = find.text('a.txt +2');
    await tester.tap(find.bySemanticsLabel('Comment on line 2'));
    await tester.pumpAndSettle();
    await typeInto(
      tester,
      find.byKey(const Key('diff-comment-field')),
      'Rename this.',
    );
    await tap(tester, find.text('Comment'));
    expectOne(chip);

    Future<void> reconnect() async {
      final next = FakeAgentHost()..threadList = [threadOf('thread-1')];
      next.session
        ..turnList = twoTurns
        ..changes = project.session.changes
        ..patches = project.session.patches;
      project.session.fail('offline');
      await tester.pump();
      project = next;
      await state.addHost(null, next);
      await tester.pumpAndSettle();
    }

    await reconnect();
    expectOne(chip);

    final sending = project.session.gates['send'] = Completer<void>();
    project.session.sendError = StateError('offline');
    await writeIn(tester, find.byKey(const Key('composer')), 'Fix it');
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Submit message'));
    expectNone(chip);
    await reconnect();
    await letArrive(tester, sending);
    expectOne(chip);

    final listed = state.thread.listed!;
    await state.delete(listed, worktree: false);
    await state.openListed(listed);
    await tester.pumpAndSettle();
    expectNone(chip);
  });

  testWidgets('a commit chosen among the branch’s shows its own files', (
    tester,
  ) async {
    await show(tester, turns: twoTurns);
    project.session.gitBackend.commits = BranchCommits(
      commits: [
        BranchCommit(sha: 'abcdef1234567890', subject: 'Add the form'),
        BranchCommit(sha: '1234567abcdef890', subject: 'Start it'),
      ],
      truncated: false,
    );
    await tap(tester, find.text('Latest turn').last);
    await tapTexts(tester, ['Commits', 'Add the form']);
    expect(
      project.session.gitBackend.calls,
      contains('files of commit abcdef1234567890'),
    );
  });

  testWidgets('Edit from here offers no file revert in a shared folder', (
    tester,
  ) async {
    final session = FakeSession()
      ..turnList = [turnOf(1, revertible: .sharedFolder)];
    final state = SessionState(FakeAgentHost(session: session));
    addTearDown(state.dispose);
    await tester.pump();
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(tester, const Scaffold());
    unawaited(
      confirmRevert(tester.element(find.byType(Scaffold)), state.thread, 1),
    );
    await tester.pumpAndSettle();
    expectTexts(['Revert and keep changes'], none: ['Revert files too']);
  });
}
