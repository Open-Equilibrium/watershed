import 'package:flutter_test/flutter_test.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> showFinished(WidgetTester tester, {int files = 0}) =>
      showChat(
        tester,
        clock: () => DateTime(2026, 12, 21),
        transcript: [userMessage(1, 'Fix login'), reply(1, 'Done.')],
        turns: [
          turnOf(
            1,
            prompt: 'Fix login',
            files: files,
            added: files * 2,
            removed: files,
          ),
        ],
      );

  testWidgets('Edit from here rewinds the chat and returns the prompt, and '
      'Revert files too also undoes the turn’s files', (tester) async {
    final chat = await showFinished(tester, files: 1);
    chat.session.revertedPrompt = 'Fix login';
    await chat.hover(find.text('Fix login'));
    await tap(tester, find.byTooltip('Edit from here'));
    expectOne(find.text('Edit from here?'));
    await tap(tester, find.text('Revert and keep changes'));
    expect(chat.actions, ['revert 1 files=false']);
    expect(chat.draft.text, 'Fix login');

    await tap(tester, find.text('Revert files to before this turn…'));
    expectOne(find.text('Edit from here?'));
    await tap(tester, find.text('Revert files too'));
    expect(chat.actions.last, 'revert 1 files=true');
  });

  testWidgets('a task list opens into its steps with their status', (
    tester,
  ) async {
    await showChat(
      tester,
      transcript: [
        chatItem(
          item(
            1,
            .taskList,
            steps: [
              step('Plan research', .completed),
              step('Explore', .running),
              step('Write report', .pending),
            ],
          ),
          1,
          '',
        ),
        reply(1, 'Done.'),
      ],
      turns: [runningTurn(1)],
    );
    expectNone(find.byTooltip('Fork from this response'));
    expectNone(find.text('Plan research'));
    await tap(tester, find.text('Tasks 1/3 · Explore'));
    for (final text in [
      'Plan research',
      'Write report',
      'Completed',
      'Running',
      'Pending',
    ]) {
      expectOne(find.text(text));
    }
  });

  testWidgets('reverting files refuses changes made during confirmation', (
    tester,
  ) async {
    final chat = await showFinished(tester, files: 1);
    await chat.hover(find.text('Fix login'));
    await tap(tester, find.byTooltip('Edit from here'));
    chat.git.current = gitStatusOf(changes: [fileOf('late')]);
    await tap(tester, find.text('Revert files too'));
    expect(chat.actions, isEmpty);
  });
}
