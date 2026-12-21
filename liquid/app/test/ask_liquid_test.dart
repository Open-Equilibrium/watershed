import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_folders.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

class _Folders extends ThreadFolders {
  _Folders() : super('/threads');

  @override
  Future<String> create() async => '/threads/2026-12-19 1126';
}

void main() {
  testWidgets('leaving the agent shell withdraws Ask Tide from the Workspace', (
    tester,
  ) async {
    final kit = PageKit(statusBar: true);
    await kit.show(tester, const [TextPart('Hello')]);
    expect(kit.workspace.askLiquid, isNotNull);
    expect(kit.workspace.askTide, isNotNull);
    await tester.pumpWidget(const SizedBox());
    expect(kit.workspace.askLiquid, isNull);
    expect(kit.workspace.askTide, isNull);
  });

  testWidgets('a fix request starts a Tide thread without a project and '
      'sends it at once', (tester) async {
    final kit = PageKit();
    final host = FakeAgentHost();
    final session = SessionState(host, folders: _Folders());
    await session.loadStart();
    await kit.show(tester, const [TextPart('Hello')], session: session);

    await kit.workspace.askTide!('budget_check.py line 3');
    await tester.pumpAndSettle();

    expectNone(find.byKey(const Key('project picker')));
    expect(session.thread.builtIn, isTrue);
    expect(session.thread.draft, isFalse);
    expect(
      host.calls.where((call) => call.startsWith('start ')).single,
      allOf(startsWith('start budget_check.py line 3 '), endsWith('built-in')),
    );
  });
}
