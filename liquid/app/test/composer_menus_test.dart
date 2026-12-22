import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'composer_row_test.dart' show codex;
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  setUp(readPlainMarkdown);

  final picker = find.byKey(const Key('model picker'));

  Future<ChatBench> show(WidgetTester tester, {String? open}) => showChat(
    tester,
    open: open,
    transcript: [userMessage(1, 'Run the build')],
    prepare: (host) {
      host.providerList = [codex];
      host.session.chosen = const BridgeModelChoice(
        instance: 'codex',
        model: 'gpt-6-2-sol',
        optionIds: [],
        values: [],
      );
      for (final git in [host.gitBackend, host.session.gitBackend]) {
        git
          ..current = gitStatusOf()
          ..refList = [refOf('main', isDefault: true), refOf('develop')];
      }
    },
  );

  Future<void> toggles(
    ChatBench chat,
    LogicalKeyboardKey key,
    Finder menu,
  ) async {
    expectNone(menu);
    await chat.press(key, shift: true);
    expect(menu, findsWidgets);
    await chat.press(key, shift: true);
    expectNone(menu);
  }

  testWidgets('a new thread’s model, permissions, workspace and host open and '
      'close with their keys', (tester) async {
    final chat = await show(tester);
    await toggles(chat, LogicalKeyboardKey.keyM, picker);
    await toggles(chat, LogicalKeyboardKey.keyA, find.text('Supervised'));
    await toggles(chat, LogicalKeyboardKey.keyX, find.text('Current checkout'));
    await toggles(
      chat,
      LogicalKeyboardKey.keyH,
      find.text(chat.state.hostNameOf(null)),
    );
  });

  testWidgets('the effort key opens the model picker on its levels', (
    tester,
  ) async {
    final chat = await show(tester);
    await chat.press(LogicalKeyboardKey.keyE, shift: true);
    expectOne(picker);
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.enter);
    expect(chat.state.thread.model.value?.values, ['high']);
  });

  testWidgets('the branch key offers the base of a new worktree, and the '
      'branch of a thread', (tester) async {
    final chat = await show(tester);
    chat.state.thread.newWorktree.value = true;
    await tester.pumpAndSettle();
    await chat.press(LogicalKeyboardKey.keyG, shift: true);
    await tap(tester, find.text('develop'));
    expectOne(find.text('From develop'));

    final opened = await show(tester, open: 'thread-1');
    await opened.press(LogicalKeyboardKey.keyG, shift: true);
    expectOne(find.byKey(const Key('branch-search')));
  });

  testWidgets('the permissions key opens them in the model picker where the '
      'composer shows no chip, also from another page', (tester) async {
    final chat = await show(tester, open: 'thread-1');
    chat.state.thread.permissions.value = chat.state.defaultPermissionsFor(
      acmeRoot,
    );
    await tester.pumpAndSettle();
    await chat.press(LogicalKeyboardKey.keyU);
    await chat.press(LogicalKeyboardKey.keyA, shift: true);
    expectOne(picker);
    expect(find.text('Supervised'), findsWidgets);
  });

  testWidgets('a menu key pressed with text selected on a Page opens the '
      'thread’s menu and leaves the text alone', (tester) async {
    final session = SessionState(FakeAgentHost());
    session.chooseStartRoot(acmeRoot);
    await session.loadStart();
    final kit = PageKit();
    await kit.show(tester, const [TextPart('Plan')], session: session);
    await place(tester, 0, (para: 0, offset: 0));
    editorOf(tester, 0).selectAll();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyX);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    expect(find.text('Current checkout'), findsWidgets);
    expect(kit.fake.sectionsOf(kit.page), [
      ['Plan'],
    ]);
  });
}
