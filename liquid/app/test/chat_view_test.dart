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

  testWidgets('a failed response does not credit the viewer with stopping it', (
    tester,
  ) async {
    await showChat(
      tester,
      transcript: [command(10, 1, 'build')],
      turns: [turnOf(1, status: .aborted, startedMs: 0, endedMs: 240000)],
    );
    expectOne(find.textContaining('4m'));
    expectNone(
      find.textContaining(RegExp(r'\byou\b.*4m', caseSensitive: false)),
    );
  });

  testWidgets('a busy thread explains why it cannot rewind', (tester) async {
    final chat = await showFinished(tester);
    chat.state.thread.status.value = .running;
    await chat.hover(find.text('Fix login'));
    await tap(tester, find.byTooltip('Edit from here'));
    expect(chat.state.notice.value, isNotNull);
    expect(chat.actions, isEmpty);
  });

  testWidgets('watching a turn marks it read only in a focused window', (
    tester,
  ) async {
    final chat = await showChat(tester, turns: [runningTurn(1)]);
    final session = chat.session;
    final opened = session.visits;
    session.tell(turnsChanged(1, [turnOf(1)]));
    await tester.pumpAndSettle();
    expect(session.visits, opened + 1);
    tester.binding.handleAppLifecycleStateChanged(.inactive);
    session.tell(turnsChanged(2, [turnOf(2)]));
    await tester.pumpAndSettle();
    expect(session.visits, opened + 1);
    tester.binding.handleAppLifecycleStateChanged(.resumed);
    await tester.pumpAndSettle();
    expect(session.visits, opened + 2);
  });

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
