import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/folded_text.dart';
import 'package:liquid/src/agent/held_list.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/side_chat.dart';
import 'package:liquid/src/diff/diff_view.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/theme/look.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _group = find.byKey(const Key('tool group'));

BridgeItem _steer(int id, {bool waiting = false}) => item(
  id,
  .userMessage,
  ended: true,
  steer: BridgeSteer(waiting: waiting, promoted: false),
);

List<BridgePasted> _boldMarkdown(String text) => [
  for (final paragraph in text.split('\n\n'))
    BridgePasted(
      kind: .paragraph,
      paragraph: BridgeParagraph(
        id: '',
        style: .paragraph,
        indent: 0,
        runs: [
          for (final (index, part) in paragraph.split('**').indexed)
            if (part.isNotEmpty)
              BridgeRun(
                text: part,
                marks: [if (index.isOdd) const BridgeMark(kind: .bold)],
              ),
        ],
      ),
      language: '',
      text: '',
    ),
];

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> showFinished(
    WidgetTester tester, {
    int files = 0,
    int? endedMs,
    List<BridgeTranscriptItem> after = const [],
  }) => showChat(
    tester,
    clock: () => DateTime(2026, 12, 21),
    transcript: [userMessage(1, 'Fix login'), reply(1, 'Done.'), ...after],
    turns: [
      turnOf(
        1,
        prompt: 'Fix login',
        files: files,
        added: files * 2,
        removed: files,
        endedMs: endedMs,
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

  testWidgets('a thread opens at its end, or with your last message at the top '
      'when the setting says so', (tester) async {
    for (final atLast in [false, true]) {
      await showChat(
        tester,
        size: const Size(1600, 700),
        chat: ChatSettingsController(ChatSettings(openAtLastMessage: atLast)),
        transcript: [
          for (var turn = 1; turn < 6; turn++) ...[
            userMessage(turn, 'Question $turn'),
            reply(
              turn,
              [for (var i = 0; i < 40; i++) 'Line $i of $turn'].join('\n\n'),
            ),
          ],
        ],
      );
      await tester.pumpAndSettle();
      final list = tester.getRect(find.byType(HeldList));
      final question = find.text('Question 5').hitTestable();
      if (atLast) {
        expectOne(question);
        final top = tester.getTopLeft(question).dy - list.top;
        expect(top, inInclusiveRange(0, 60));
      } else {
        expectNone(question);
        expectOne(find.textContaining('Line 39 of 5').hitTestable());
      }
    }
  });

  testWidgets('every finished reply and every prompt shows when it was sent, '
      'with the day once it is not today', (tester) async {
    final now = DateTime(2026, 12, 21, 12);
    int at(int day, int hour) =>
        DateTime(2026, 12, day, hour).millisecondsSinceEpoch;
    BridgeTranscriptItem said(int id, ItemKind kind, int atMs) =>
        chatItem(item(id, kind, ended: true, atMs: atMs), 1, 'Said $id');
    await showChat(
      tester,
      clock: () => now,
      transcript: [
        said(11, .userMessage, at(20, 9)),
        said(12, .assistantMessage, at(21, 8)),
        said(13, .assistantMessage, at(21, 10)),
      ],
    );
    for (final time in ['yesterday at 09:00', '08:00', '10:00']) {
      expectOne(find.text(time));
    }
  });

  testWidgets('a long prompt folds to 176 px and opens in full', (
    tester,
  ) async {
    final long = [for (var n = 0; n < 40; n++) 'Line $n'].join('\n');
    await showChat(tester, transcript: [userMessage(1, 'Short')]);
    expectNone(find.text('Show full message'));
    await showChat(tester, transcript: [userMessage(1, long)]);
    double height() => tester.getSize(find.byType(FoldedText)).height;
    final button = tester.getSize(find.byType(FoldedText)).height - 176;
    expect(button, inInclusiveRange(1, 40));
    await tap(tester, find.text('Show full message'));
    expect(height(), greaterThan(352));
    await tap(tester, find.text('Show less'));
    expect(height(), 176 + button);
  });

  testWidgets('a turn ends with its changes, and with Open diff in Git', (
    tester,
  ) async {
    final chat = await showFinished(tester, files: 2);
    for (final text in ['2 changed files', '+4', '−2']) {
      expectOne(find.text(text));
    }
    await tap(tester, find.text('Open diff'));
    expectOne(find.byType(DiffView));
    await chat.setGit(gitStatusOf(repository: false));
    expectOne(find.text('2 changed files'));
    expectNone(find.text('Open diff'));
  });

  testWidgets('a run of steers shows one Steer marker, which says while the '
      'agent has not read it', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [
        userMessage(1, 'Run it'),
        chatItem(_steer(12, waiting: true), 1, 'You okay?'),
        chatItem(_steer(13), 1, 'Hello?'),
      ],
    );
    expectOne(find.text('Steer · waiting to be read'));
    await chat.emit(.itemUpdated, turn: 1, item: _steer(12));
    expectOne(find.text('Steer'));
    expectNone(find.text('Steer · waiting to be read'));
  });

  testWidgets('a finished turn folds its work into its time, and the fold '
      'opens to the work; a stopped turn says so', (tester) async {
    for (final (status, label) in [
      (TurnStatus.completed, 'Worked for 12s'),
      (TurnStatus.aborted, 'You stopped after 12s'),
    ]) {
      await showChat(
        tester,
        transcript: [
          userMessage(1, 'Fix it'),
          command(43, 1, 'npm test'),
          command(44, 1, 'npm run lint'),
          reply(1, 'Done'),
        ],
        turns: [turnOf(1, status: status, startedMs: 1000, endedMs: 13000)],
      );
      expectOne(find.text('Done'));
      expectNone(_group);
      await tap(tester, find.text(label));
      expectOne(_group);
    }
  });

  testWidgets('a tool group scrolls within T3’s 18 rem, and a row in it opens '
      'to its command and output', (tester) async {
    await showChat(
      tester,
      transcript: [
        userMessage(1, 'Fix it'),
        command(43, 1, 'npm test', out: 'All 12 passed'),
        for (var n = 0; n < 30; n++) command(50 + n, 1, 'step $n'),
      ],
    );
    await tap(tester, _group);
    expect(
      tester.getSize(find.bySemanticsLabel('Tool calls')).height,
      lessThanOrEqualTo(288),
    );
    expectNone(find.text('All 12 passed'));
    await tap(
      tester,
      find.textContaining('npm test', findRichText: true).first,
    );
    expectOne(find.text('All 12 passed'));
    expectOne(find.text('\$ npm test'));
  });

  testWidgets('reasoning reads as Markdown in its opened tool group: one line '
      'that opens to the whole thought, and none when it is empty', (
    tester,
  ) async {
    ChatMarkdown.read = _boldMarkdown;
    await showChat(
      tester,
      transcript: [
        userMessage(1, 'Chart it'),
        thought(41, '**Designing native chart UI**\n\nCompare the\nbars.'),
        thought(42, '  '),
        command(43, 1, 'npm test'),
      ],
    );
    expectOne(find.text('Ran 1 command'));
    expectNone(find.byIcon(LucideIcons.brain));
    await tap(tester, _group);
    expectOne(find.text('Designing native chart UI Compare the bars.'));
    await tap(tester, find.byIcon(LucideIcons.brain));
    expectOne(
      find.descendant(
        of: find.descendant(
          of: find.byType(ChatView),
          matching: find.byType(MarkdownView),
        ),
        matching: find.textContaining('Compare the', findRichText: true),
      ),
    );
    expectNone(find.textContaining('**'));
  });

  testWidgets('a minimap shorter than its prompts groups them, and a group '
      'lists its prompts', (tester) async {
    final chat = await showChat(
      tester,
      size: const Size(1600, 400),
      transcript: [
        for (var turn = 1; turn <= 40; turn++)
          userMessage(turn, 'Prompt $turn'),
      ],
    );
    final marks = find.byKey(const Key('minimap mark'));
    expect(marks.evaluate().length, lessThan(40));
    await chat.hover(marks.last);
    await tap(tester, marks.last);
    final newest = find.descendant(
      of: find.byType(Menu),
      matching: find.text('Prompt 40'),
    );
    await tap(tester, newest);
    expectNone(find.byType(Menu));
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

  testWidgets('a stopped command, a failed edit and a failed compaction say '
      'so', (tester) async {
    const edit = BridgeToolUse(
      action: .edit,
      files: ['a.dart'],
      operation: .edit,
      integration: false,
    );
    const compaction = BridgeChatEvent(
      kind: .compaction,
      state: .failed,
      note: 'No room',
      from: [],
    );
    for (final (step, label) in [
      (commandItem(3, 'npm test', stopped: true), 'Stopped'),
      (
        item(4, .fileChange, used: edit, ended: true, failed: true),
        'Failed to edit a.dart',
      ),
      (
        item(5, .event, event: compaction, ended: true),
        'Context compaction failed  No room',
      ),
    ]) {
      await showChat(
        tester,
        transcript: [userMessage(1, 'Go'), chatItem(step, 1, '')],
      );
      expectOne(find.textContaining(label, findRichText: true));
    }
    await showChat(
      tester,
      chat: ChatSettingsController(ChatSettings(toolCalls: .hideSuccessful)),
      transcript: [command(11, 1, 'npm test', stopped: true)],
    );
    expectOne(find.textContaining('npm test'));
  });

  testWidgets('a subagent opens beside the Chat', (tester) async {
    const event = BridgeChatEvent(
      kind: .subagent,
      state: .completed,
      title: 'Write docs',
      thread: 'thread-9',
      from: [],
    );
    final chat = await showChat(
      tester,
      transcript: [
        userMessage(1, 'Go'),
        chatItem(item(20, .event, ended: true, event: event), 1, ''),
      ],
    );
    await pressTold(tester, 'Open subagent thread');
    expect(chat.state.open.value.thread, 'thread-1');
    expectOne(find.byType(SideChatPane));
  });

  testWidgets('messages and the composer grow with the chat width', (
    tester,
  ) async {
    final chat = await showFinished(tester);
    double composer() =>
        tester.getSize(find.byKey(const Key('composer'))).width;
    final comfortable = composer();
    Future<void> widen(ChatWidth width) => tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light, Look(chatWidth: width)),
        home: Scaffold(body: AgentShell(state: chat.state)),
      ),
    );
    await widen(.wide);
    await tester.pumpAndSettle();
    final wide = composer();
    expect(wide, greaterThan(comfortable));
    await widen(.full);
    await tester.pumpAndSettle();
    expect(composer(), greaterThanOrEqualTo(wide));
    expect(tester.takeException(), isNull);
  });
}
