import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/diff/diff_lines.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/diff/diff_panel.dart';
import 'package:liquid/src/diff/file_tile.dart';
import 'package:liquid/src/diff/stacked_diff.dart';
import 'package:liquid/src/diff/diff_settings.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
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
    PatchParser parse = parsePatch,
    Size size = const Size(1600, 900),
  }) async {
    await tester.binding.setSurfaceSize(size);
    project = FakeAgentHost(session: session);
    project.session
      ..turnList = turns
      ..changes = changes
      ..patches = patches;
    final state = SessionState(project);
    await state.open('thread-1', root: acmeRoot);
    await pumpApp(
      tester,
      AgentShell(state: state, parseDiff: parse, diffSettings: diffSettings),
    );
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyD);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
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
    expect(find.byType(DiffPanel), findsOneWidget);
    expect(find.text('Latest turn'), findsWidgets);
    expect(find.text('2 files · +2 −0'), findsOneWidget);
    expect(containing('first file'), findsOneWidget);
    expect(containing('second file'), findsOneWidget);

    await tester.tap(find.byKey(const Key('diff-panel-close')));
    await tester.pumpAndSettle();
    expect(find.byType(DiffPanel), findsNothing);
  });

  testWidgets('a refresh while a patch loads shows the newer patch', (
    tester,
  ) async {
    final change = fileOf('a.txt');
    final gate = Completer<void>();
    var parses = 0;
    final session = FakeSession()
      ..turnList = twoTurns
      ..changes = [change]
      ..patches = {'a.txt': '@@ -1 +1 @@\n-a\n+old file\n'};
    await show(
      tester,
      session: session,
      turns: twoTurns,
      changes: [change],
      patches: session.patches,
      parse: (patch) async {
        if (parses++ == 0) await gate.future;
        return parsePatch(patch);
      },
    );
    session.patches = {'a.txt': '@@ -1 +1 @@\n-a\n+new file\n'};
    session.changes = [change];
    session.emit(event(BridgeEventKind.turnsChanged, 1));
    await tester.pumpAndSettle();

    gate.complete();
    await tester.pumpAndSettle();

    expect(containing('new file'), findsOneWidget);
    expect(containing('old file'), findsNothing);
  });

  String bigPatch(int lines) => [
    '@@ -0,0 +1,$lines @@',
    for (var n = 1; n <= lines; n++) '+line $n',
    '',
  ].join('\n');

  testWidgets('a 20,000-line file builds only the rows on screen', (
    tester,
  ) async {
    await show(
      tester,
      turns: twoTurns,
      changes: [fileOf('big.txt')],
      patches: {'big.txt': bigPatch(20000)},
    );
    expect(find.byType(UnifiedLineRow), findsWidgets);
    expect(find.byType(UnifiedLineRow).evaluate().length, lessThan(100));
    expect(containing('line 20000'), findsNothing);
  });

  testWidgets('scrolling a file out and back does not fetch its patch again', (
    tester,
  ) async {
    await show(
      tester,
      turns: twoTurns,
      changes: [fileOf('big.txt'), fileOf('small.txt')],
      patches: {'big.txt': bigPatch(2000), 'small.txt': '@@ -1 +1 @@\n+tail\n'},
    );
    final scroll = tester.state<ScrollableState>(
      find
          .descendant(
            of: find.descendant(
              of: find.byType(StackedDiff),
              matching: find.byType(ListView),
            ),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    for (
      var jump = 0;
      jump < 20 && containing('tail').evaluate().isEmpty;
      jump++
    ) {
      scroll.position.jumpTo(scroll.position.maxScrollExtent);
      await tester.pumpAndSettle();
    }
    expect(containing('tail'), findsOneWidget);
    scroll.position.jumpTo(0);
    await tester.pumpAndSettle();
    expect(containing('line 1'), findsWidgets);
    expect(project.session.patchReads.where((path) => path == 'big.txt'), [
      'big.txt',
    ]);
  });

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
      expect(header, findsOneWidget);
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

  testWidgets('the turn menu lists scopes, and a turn opens', (tester) async {
    await show(tester, turns: twoTurns, changes: [fileOf('a.txt')]);
    await tester.tap(find.text('Latest turn'));
    await tester.pumpAndSettle();
    for (final name in [
      'Latest turn',
      'Turn 2',
      'Turn 1',
      'All turns',
      'Changes',
      'Uncommitted',
    ]) {
      expect(
        find.descendant(of: find.byType(Menu), matching: find.text(name)),
        findsOneWidget,
        reason: name,
      );
    }
    await tester.tap(
      find.descendant(of: find.byType(Menu), matching: find.text('Turn 1')),
    );
    await tester.pumpAndSettle();
    expect(find.text('Turn 1'), findsOneWidget);
    expect(project.session.calls, contains('changes 1..1'));

    await chooseScope(tester, 'Turn 1', 'All turns');
    expect(find.text('All turns'), findsOneWidget);
    expect(project.session.calls, contains('changes 1..2'));
  });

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
      expect(find.text('origin/main'), findsOneWidget);

      await tap(tester, find.text('origin/main'));
      await tester.pumpAndSettle();
      await tap(tester, find.text('develop'));
      await tester.pumpAndSettle();
      expect(
        project.session.gitBackend.calls,
        contains('branch changes base=develop'),
      );
      expect(find.text('develop'), findsOneWidget);
    },
  );

  testWidgets('a comment on lines goes with the next message to the agent', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await show(
      tester,
      turns: twoTurns,
      changes: [fileOf('a.txt')],
      patches: {'a.txt': '@@ -1 +1,3 @@\n a\n+b\n+c\n'},
    );
    await tester.tap(find.bySemanticsLabel('Comment on line 2'));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.tap(find.bySemanticsLabel('Comment on line 3'));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pumpAndSettle();

    await tester.enterText(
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

    await tester.enterText(find.byKey(const Key('composer')), 'Please fix it');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Submit message'));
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
    semantics.dispose();
  });

  testWidgets('reverts the shown turn, but not all turns', (tester) async {
    await show(tester, turns: twoTurns, changes: [fileOf('a.txt')]);
    await tester.tap(find.text('Revert files to before this turn…'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Revert and keep changes'));
    await tester.pumpAndSettle();
    expect(project.session.calls, contains('revert 2 files=false'));

    await chooseScope(tester, 'Latest turn', 'All turns');
    expect(find.text('Revert files to before this turn…'), findsNothing);
  });
}
