import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';

Future<void> key(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pumpAndSettle();
}

void main() {
  late FakeAgentHost project;
  var sequence = 0;

  Future<void> show(
    WidgetTester tester, {
    List<BridgeThreadSummary> threads = const [],
    WorkspaceState? workspace,
  }) async {
    await tester.binding.setSurfaceSize(const Size(1600, 900));
    sequence = 0;
    project = FakeAgentHost()..threadList = threads;
    final state = SessionState(project);
    await tester.pump();
    await state.openThread('thread-1', root: acmeRoot);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: AgentShell(
          state: state,
          workspace: workspace,
          parseDiff: parsePatch,
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> ask(WidgetTester tester, String id, String text) async {
    project.session.emit(
      event(
        BridgeEventKind.requestOpened,
        ++sequence,
        request: questionsOf(id, [questionOf('name', text)]),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> read(WidgetTester tester) =>
      tester.pump(const Duration(milliseconds: 500));

  testWidgets(
    'a question takes the keys without a click, and esc dismisses it',
    (tester) async {
      await show(tester);
      await ask(tester, 'q1', 'Your name');
      await read(tester);
      await key(tester, LogicalKeyboardKey.escape);
      expect(project.session.calls, ['dismiss q1']);
    },
  );

  testWidgets('a question shows the chat over an open Page and History', (
    tester,
  ) async {
    final workspace = WorkspaceState(FakeWorkspace());
    addTearDown(workspace.dispose);
    workspace.open.value = await workspace.start(show: true);
    await show(tester, workspace: workspace);
    expect(workspace.open.value, isNotNull);
    workspace.history.value = (block: null, name: '', request: null);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('history')), findsOneWidget);

    await ask(tester, 'q1', 'Your name');
    expect(workspace.open.value, isNull);
    expect(workspace.history.value, isNull);
    expect(find.byKey(const Key('history')), findsNothing);
  });

  testWidgets('a repeated key counts as person input, so a pending focus goes '
      'stale', (tester) async {
    final workspace = WorkspaceState(FakeWorkspace());
    addTearDown(workspace.dispose);
    workspace.open.value = await workspace.start(show: true);
    await show(tester, workspace: workspace);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.keyA);
    final request = workspace.beginNavigation();
    expect(requestIsCurrent(request), isTrue);
    await tester.sendKeyRepeatEvent(LogicalKeyboardKey.keyA);
    expect(requestIsCurrent(request), isFalse);
  });
}
