import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';

import 'chat_kit.dart';
import 'composer_row_test.dart' show codex;
import 'fake_backend.dart';
import 'focus_kit.dart';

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

  testWidgets('the effort key opens the model picker on its levels', (
    tester,
  ) async {
    final chat = await show(tester);
    await chat.press(.keyE, shift: true);
    expectOne(picker);
    await key(tester, .arrowDown);
    await key(tester, .enter);
    expect(chat.state.thread.model.value?.values, ['high']);
  });

  testWidgets('the branch key offers the base of a new worktree, and the '
      'branch of a thread', (tester) async {
    final chat = await show(tester);
    chat.state.thread.newWorktree.value = true;
    await tester.pumpAndSettle();
    await chat.press(.keyG, shift: true);
    await tap(tester, find.text('develop'));
    expectOne(find.text('From develop'));

    final opened = await show(tester, open: 'thread-1');
    await opened.press(.keyG, shift: true);
    expectOne(find.byKey(const Key('branch-search')));
  });
}
