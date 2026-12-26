import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/editing/lines.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/agent/file_selection.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/diff/diff_lines.dart';
import 'package:liquid/src/diff/diff_view.dart';
import 'package:liquid/src/diff/file_tile.dart';
import 'package:liquid/src/diff/revert_dialog.dart';
import 'package:liquid/src/diff/stacked_diff.dart';
import 'package:liquid/src/diff/diff_settings.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'diff_kit.dart';
import 'focus_kit.dart';

void main() {
  late FakeAgentHost project;

  Future<void> show(
    WidgetTester tester, {
    List<BridgeTurn> turns = const [],
    List<BridgeFileChange> changes = const [],
    Map<String, String> patches = const {},
    FakeSession? session,
    DiffSettingsController? diffSettings,
    Size size = const Size(1600, 900),
  }) async {
    await tester.binding.setSurfaceSize(size);
    project = FakeAgentHost(session: session);
    project.session
      ..turnList = turns
      ..changes = changes
      ..patches = patches;
    final state = SessionState(project);
    await tester.pump();
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(tester, AgentShell(state: state, diffSettings: diffSettings));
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
    await tester.tap(find.text(current));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(of: find.byType(Menu), matching: find.text(name)),
    );
    await tester.pumpAndSettle();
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
    );
    expectOne(find.byType(DiffView));
    expect(find.text('Latest turn'), findsWidgets);
    expectOne(find.text('2 files · +2 −0'));
    expectOne(containing('first file'));
    expectOne(containing('second file'));

    await tester.tap(find.bySemanticsLabel('Close Diff'));
    await tester.pumpAndSettle();
    expectNone(find.byType(DiffView));
  });

  String bigPatch(int lines) => [
    '@@ -0,0 +1,$lines @@',
    for (var n = 1; n <= lines; n++) '+line $n',
    '',
  ].join('\n');

  testWidgets(
    'revealing a file below an expanded 2,000-line file shows its header',
    (tester) async {
      await show(
        tester,
        turns: twoTurns,
        changes: [fileOf('big.txt'), fileOf('small.txt')],
        patches: {
          'big.txt': bigPatch(2000),
          'small.txt': '@@ -1 +1 @@\n+tail\n',
        },
      );
      await tester.tap(
        find.descendant(
          of: find.byType(FileTile),
          matching: find.text('small.txt'),
        ),
      );
      await tester.pumpAndSettle();

      final header = find.descendant(
        of: find.byType(StackedDiff),
        matching: find.text('small.txt'),
      );
      expectOne(header);
      final list = tester.getRect(
        find.descendant(
          of: find.byType(StackedDiff),
          matching: find.byType(ListView),
        ),
      );
      final rect = tester.getRect(header);
      expect(rect.top, greaterThanOrEqualTo(list.top));
      expect(rect.bottom, lessThanOrEqualTo(list.bottom));
    },
  );

  testWidgets('the header of the chosen file shows the focus while the file '
      'tree is hidden', (tester) async {
    await show(
      tester,
      turns: twoTurns,
      changes: [fileOf('a.txt'), fileOf('src/b.txt')],
      patches: {
        for (final name in ['a.txt', 'src/b.txt'])
          name: '@@ -0,0 +1 @@\n+$name\n',
      },
    );
    final header = headerOf('src/b.txt');
    expect(ringedHeaders(tester), isEmpty);
    await key(tester, .arrowDown);
    expect(tester.getSemantics(header), isSemantics(hasSelectedState: false));
    await key(tester, .arrowUp);
    await tap(tester, find.text('Hide file tree'));
    expect(ringedHeaders(tester), ['a.txt']);
    expectAnnounced(tester, 'a.txt');
    await key(tester, .arrowDown);
    expect(ringedHeaders(tester), ['src/b.txt']);
    expectAnnounced(tester, 'src/b.txt');
    await key(tester, .arrowLeft);
    expect(ringedHeaders(tester), ['a.txt']);
    await key(tester, .arrowRight);
    expect(ringedHeaders(tester), ['src/b.txt']);

    final field = find.byKey(const Key('diff-comment-field'));
    await tap(tester, find.bySemanticsLabel('Comment on line 1').first);
    await typeAtOnce(tester, field, 'Why');
    expect(ringedHeaders(tester), isEmpty);
    expect(tester.getSemantics(header), isSemantics(isLiveRegion: false));

    final composer = find.byKey(const Key('composer'));
    await writeIn(tester, composer, 'Fix');
    final before = tester.element(field);
    final state = tester.widget<AgentShell>(find.byType(AgentShell)).state!;
    state.thread.diff.changed.value = [...project.session.changes];
    await tester.pumpAndSettle();
    expect(tester.element(field), isNot(same(before)));
    expect(textIn(tester, composer).focus.hasPrimaryFocus, isTrue);
  });

  testWidgets('⌥↓ and ⌥↑ go to the next change, also in the next file, and ↓ '
      'to the next file; changed lines are walked anew', (tester) async {
    String changes(String name) => [
      for (final at in [10, 200, 400])
        '@@ -$at,51 +$at,51 @@\n-old\n+$name $at\n${' same\n' * 50}',
    ].join();
    await show(
      tester,
      turns: twoTurns,
      changes: [fileOf('a.txt'), fileOf('b.txt')],
      patches: {'a.txt': changes('a'), 'b.txt': changes('b')},
    );
    final list = tester.getRect(
      find.descendant(
        of: find.byType(StackedDiff),
        matching: find.byType(ListView),
      ),
    );
    void expectOnTop(Finder finder) => expect(
      tester.getRect(finder).top,
      inInclusiveRange(list.top, list.top + 3 * UnifiedLineRow.height),
    );
    for (final text in ['a 10', 'a 200', 'a 400', 'b 10', 'b 200']) {
      await chord(tester, .altLeft, .arrowDown);
      expectOnTop(containing(text));
    }
    for (final text in ['b 10', 'a 400']) {
      await chord(tester, .altLeft, .arrowUp);
      expectOnTop(containing(text));
    }
    await key(tester, .arrowDown);
    expectOnTop(
      find.descendant(
        of: find.byType(StackedDiff),
        matching: find.text('b.txt'),
      ),
    );

    for (final text in ['b 10', 'b 200']) {
      await chord(tester, .altLeft, .arrowDown);
      expectOnTop(containing(text));
    }
    await key(tester, .keyW);
    await chord(tester, .altLeft, .arrowDown);
    expectOnTop(containing('b 10'));
  });

  testWidgets('a cut file says so below its lines and still opens', (
    tester,
  ) async {
    const patch = '@@ -1 +1 @@\n+the first line\n';
    final session = FakeSession()
      ..incomplete = true
      ..cut = {'big.txt', 'gone.txt'};
    await show(
      tester,
      turns: twoTurns,
      changes: [
        fileOf('big.txt', added: 28000),
        fileOf('gone.txt', status: .deleted, removed: 28000),
        fileOf('small.txt'),
      ],
      patches: {'big.txt': patch, 'gone.txt': patch, 'small.txt': patch},
      session: session,
    );
    expectOne(find.textContaining('Some changes may be missing here'));
    expect(containing('the first line'), findsNWidgets(3));
    expect(
      find.text('This file is too large to show in full.'),
      findsNWidgets(2),
    );
    final view = tester.widget<DiffView>(find.byType(DiffView));
    expect(view.state.thread.diff.changed.value, hasLength(3));

    await tap(tester, find.text('Open file'));
    expect(view.state.thread.session, isNotNull);
    expectNone(find.byType(DiffView));
    expect(find.text('big.txt'), findsWidgets);
  });

  testWidgets('only the files in view load their text, each from the commit '
      'their list was made against', (tester) async {
    final git = FakeGit(status: gitStatusOf(branch: 'feature'))
      ..mergeBase = 'abc'
      ..branchFiles = [
        for (var n = 100; n < 300; n++) fileOf('file$n.txt', added: 30),
      ];
    await show(
      tester,
      turns: twoTurns,
      session: FakeSession()..gitBackend = git,
    );
    await chooseScope(tester, 'Latest turn', 'Changes');
    expectOne(find.text('200 files · +6000 −0'));
    final read = git.calls.where((call) => call.startsWith('patch of'));
    expect(read, contains('patch of file100.txt since abc'));
    expect(read.length, lessThan(20));
  });

  test(
    'a file of another repository opens only inside the thread’s folder',
    () {
      final thread = SessionState(FakeAgentHost()).thread..root = '/p';
      final file = fileOf('a.txt');
      expect(thread.openablePath(file), 'a.txt');
      expect(thread.openablePath(fileOf('../web/a.txt')), isNull);
      expect(thread.openablePath(fileOf('a.txt', status: .deleted)), isNull);
      BridgeRepository at(String cwd) => .new(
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

  testWidgets(
    'Changes compares the branch with the base picked in its header',
    (tester) async {
      await show(tester, turns: twoTurns);
      project.session.gitBackend
        ..refList = [refOf('main', isDefault: true), refOf('develop')]
        ..branchFiles = [fileOf('feature.txt')]
        ..change(
          gitStatusOf(
            branch: 'feature',
            defaultBranch: false,
            branchBase: 'origin/main',
          ),
        );
      await chooseScope(tester, 'Latest turn', 'Changes');
      await tester.pumpAndSettle();
      expectOne(find.text('origin/main'));

      await tap(tester, find.text('origin/main'));
      await tester.pumpAndSettle();
      await tap(tester, find.text('develop'));
      await tester.pumpAndSettle();
      expect(
        project.session.gitBackend.calls,
        contains('files of branch develop'),
      );
      expectOne(find.text('develop'));
    },
  );

  testWidgets('one commit of the branch shows on its own and links to GitHub', (
    tester,
  ) async {
    await show(tester, turns: twoTurns);
    project.session.gitBackend
      ..branchFiles = [fileOf('feature.txt')]
      ..commits = BridgeBranchCommits(
        commits: [
          BridgeBranchCommit(sha: 'abcdef1234567890', subject: 'Add the form'),
          BridgeBranchCommit(sha: '1234567abcdef890', subject: 'Start it'),
        ],
        truncated: true,
      );
    project.gitProjectList = [
      const BridgeHostProject(
        root: acmeRoot,
        title: 'acme',
        remoteUrl: 'https://github.com/acme/shop.git',
      ),
    ];
    await tap(tester, find.text('Latest turn').last);
    await tap(tester, find.text('Commits'));
    expectOne(find.text('Showing latest 2 commits'));
    await tap(tester, find.text('Add the form'));

    expect(
      project.session.gitBackend.calls,
      contains('files of commit abcdef1234567890'),
    );
    expectOne(find.text('Add the form'));
    expect(find.text('feature.txt'), findsWidgets);
    expectOne(
      find.byTooltip('https://github.com/acme/shop/commit/abcdef1234567890'),
    );
  });

  testWidgets('a branch without commits of its own says so', (tester) async {
    await show(tester, turns: twoTurns);
    await tap(tester, find.text('Latest turn').last);
    await tap(tester, find.text('Commits'));
    expectOne(find.text('No commits on this branch.'));
  });

  testWidgets('the Diff compares another repository the thread changed', (
    tester,
  ) async {
    final session = FakeSession()
      ..repositoryList = [
        BridgeRepository(
          name: 'api',
          repositoryPath: '/p/api',
          cwd: '/p/api',
          branch: 'api-work',
          isRepository: true,
          changedFiles: 1,
          insertions: 1,
          deletions: 0,
        ),
      ];
    session.repositoryGits['/p/api'] = FakeGit()
      ..branchFiles = [fileOf('server.txt')];
    await show(tester, turns: twoTurns, session: session);
    await chooseScope(tester, 'Latest turn', 'Changes');
    expectNone(find.text('server.txt'));

    final picker = find.byWidgetPredicate(
      (widget) => widget is MenuButton<BridgeRepository?>,
    );
    await tap(tester, picker);
    await tap(
      tester,
      find.descendant(of: find.byType(Menu), matching: find.text('api')),
    );
    expect(find.text('server.txt'), findsWidgets);
    expectOne(find.text('api-work'));

    final read = session.repositoryGits['/p/api']!.calls.length;
    await tap(tester, find.byTooltip('Refresh diff'));
    expect(session.repositoryGits['/p/api']!.calls.length, greaterThan(read));
  });

  group('a turn that changed several repositories', () {
    const patch = '@@ -1 +1,2 @@\n a\n+from the server\n';
    const api = BridgeRepository(
      name: 'api',
      repositoryPath: '/p/api',
      cwd: '/p/api',
      branch: 'api-work',
      isRepository: true,
      changedFiles: 1,
      insertions: 1,
      deletions: 0,
    );
    final sections = find.byKey(const Key('diff sections'));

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

    Future<void> pick(WidgetTester tester, Finder picker, String name) async {
      await tap(tester, picker);
      await tap(
        tester,
        find.descendant(of: find.byType(Menu), matching: find.text(name)),
      );
    }

    testWidgets('shows them all, and one of them when it is chosen', (
      tester,
    ) async {
      await show(
        tester,
        turns: twoTurns,
        changes: [fileOf('README.md')],
        patches: {'services/api/server.txt': patch},
        session: changing(),
      );
      expectOne(find.byTooltip('Repository: All repositories'));
      expect(find.text('README.md'), findsWidgets);
      expect(find.text('services/api/server.txt'), findsWidgets);
      expect(containing('from the server'), findsWidgets);

      await tap(tester, sections);
      expectOne(find.text('services/api'));
      await tap(
        tester,
        find.descendant(of: find.byType(Menu), matching: find.text('api')),
      );
      expectOne(find.byTooltip('Repository: api'));
      expectNone(find.text('README.md'));
      expect(find.text('services/api/server.txt'), findsWidgets);

      await chooseScope(tester, 'Latest turn', 'Turn 1');
      expectOne(find.byTooltip('Repository: All repositories'));
      expect(find.text('README.md'), findsWidgets);

      await pick(tester, sections, 'acme-api');
      expect(find.text('README.md'), findsWidgets);
      expectNone(find.text('services/api/server.txt'));
    });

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
      expectNone(
        find.descendant(of: find.byType(Menu), matching: find.text('acme-api')),
      );
    });

    testWidgets('names no repository when only the folder changed', (
      tester,
    ) async {
      await show(tester, turns: twoTurns, changes: [fileOf('README.md')]);
      expectNone(sections);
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
        BridgeRepository(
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
        find.byWidgetPredicate(
          (widget) => widget is MenuButton<BridgeRepository?>,
        ),
      );
      await tap(
        tester,
        find.descendant(of: find.byType(Menu), matching: find.text(name)),
      );
    }

    await pick('api');
    expectNone(find.text('In this one.'));
    expectNone(field);
    await tap(tester, find.bySemanticsLabel('Comment on line 2'));
    await typeInto(tester, field, 'In api.');
    await tap(tester, find.text('Comment'));
    expectOne(find.text('In api.'));
    final [_, own, other] = state.thread.diff.comments.value;
    expect(own.sectionId, isNot(other.sectionId));
    expect(other.sectionTitle, endsWith('in api'));

    await chooseScope(tester, 'Changes', 'Latest turn');
    expectNone(find.text('In api.'));
  });

  testWidgets('a base has a local and a remote version, found by its name', (
    tester,
  ) async {
    await show(tester, turns: twoTurns);
    project.session.gitBackend
      ..refList = [
        refOf('main', isDefault: true),
        refOf('origin/main', remote: 'origin'),
        refOf('origin/release', remote: 'origin'),
      ]
      ..change(gitStatusOf(branch: 'feature', branchBase: 'origin/main'));
    await chooseScope(tester, 'Latest turn', 'Changes');
    await tap(tester, find.text('origin/main'));
    expect(
      find.descendant(
        of: find.byType(Dialog),
        matching: find.text('origin/main'),
      ),
      findsNothing,
    );
    expectOne(find.byTooltip('Remote only'));
    await tap(tester, find.byType(Switch));
    expect(
      project.session.gitBackend.calls,
      contains('files of branch origin/main'),
    );

    await tap(tester, find.text('origin/main'));
    await tester.enterText(find.byType(TextField).last, 'nothing');
    await tester.pumpAndSettle();
    expectOne(find.text('No matching refs.'));
  });

  testWidgets(
    'a split diff pairs edits, keeps extra additions and folds a folder',
    (tester) async {
      await show(
        tester,
        turns: twoTurns,
        changes: [fileOf('src/a.txt')],
        patches: {
          'src/a.txt': '@@ -1,2 +1,3 @@\n-old text\n+new text\n+another line\n same line\n',
        },
      );
      await tap(tester, find.text('Split'));
      final old = tester.getCenter(containing('old text'));
      final next = tester.getCenter(containing('new text'));
      expect(next.dx, greaterThan(old.dx));
      expect(next.dy, closeTo(old.dy, 1));
      expect(
        tester.getCenter(containing('another line')).dy,
        greaterThan(next.dy),
      );
      expect(containing('same line'), findsNWidgets(2));
      await tap(tester, find.text('src'));
      expectNone(containing('new text'));
      await tap(tester, find.text('src'));
      expectOne(containing('new text'));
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
    sending.complete();
    await tester.pumpAndSettle();
    expectOne(chip);

    final listed = state.thread.listed!;
    await state.delete(listed, worktree: false);
    await state.openListed(listed);
    await tester.pumpAndSettle();
    expectNone(chip);
  });

  testWidgets('reverts the shown turn, but not all turns', (tester) async {
    await show(tester, turns: twoTurns, changes: [fileOf('a.txt')]);
    await tester.tap(find.text('Revert files to before this turn…'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Revert and keep changes'));
    await tester.pumpAndSettle();
    expect(project.session.calls, contains('revert 2 files=false'));

    await chooseScope(tester, 'Latest turn', 'All turns');
    expectNone(find.text('Revert files to before this turn…'));
  });

  testWidgets('Edit from here waits for an idle thread, offers only what can '
      'be brought back and says so, and Cancel keeps the chat', (tester) async {
    final session = FakeSession()
      ..turnList = [
        turnOf(1, checkpoint: false),
        turnOf(2, revertible: .chat),
        turnOf(3, revertible: .no),
        turnOf(4, revertible: .sharedFolder),
        turnOf(5, revertible: null),
        turnOf(6, revertible: null, checkpoint: false),
      ];
    final state = SessionState(FakeAgentHost(session: session));
    addTearDown(state.dispose);
    await tester.pump();
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(tester, const Scaffold());
    Future<void> ask(int turn) async {
      unawaited(
        confirmRevert(
          tester.element(find.byType(Scaffold)),
          state.thread,
          turn,
        ),
      );
      await tester.pumpAndSettle();
    }

    state.thread.status.value = RunStatus.running;
    await ask(1);
    expectNone(find.byType(ActionDialog));

    state.thread.status.value = RunStatus.idle;
    for (final (turn, chat, files, said) in [
      (1, true, true, 'also undoes your own edits'),
      (2, true, false, 'their state from before this message'),
      (3, false, false, 'cannot go back to before this message'),
      (4, true, false, 'only restored in a worktree of the thread’s own'),
      (5, true, true, 'also undoes your own edits'),
      (6, true, false, 'Files stay as they are.'),
    ]) {
      await ask(turn);
      final expected = {
        'Revert and keep changes': chat,
        'Revert files too': files,
      };
      for (final MapEntry(key: label, value: offered) in expected.entries) {
        expect(find.text(label), offered ? findsOneWidget : findsNothing);
      }
      expectOne(find.textContaining(said));
      await tap(tester, find.text(chat ? 'Cancel' : 'Close'));
    }
    expect(session.calls.where((call) => call.startsWith('revert')), isEmpty);
  });
}
