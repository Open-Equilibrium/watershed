import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/approval_card.dart';
import 'package:liquid/src/agent/question_card.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/turn_rows.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/settings_page.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> showRunning(
    WidgetTester tester, {
    List<BridgeRequest> requests = const [],
  }) => showChat(
    tester,
    transcript: [userMessage(1, 'Run the build')],
    turns: [
      runningTurn(1, startedMs: DateTime.now().millisecondsSinceEpoch - 90000),
    ],
    requests: requests,
  );

  testWidgets('approvals wait above the composer one at a time, oldest first, '
      'and leave the replies in order', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [
        userMessage(1, 'Run the build'),
        reply(1, 'Before'),
        chatItem(item(13, .approvalRequest, requestId: 'a1'), 1, ''),
        chatItem(item(14, .assistantMessage, ended: true), 1, 'After'),
      ],
      turns: [runningTurn(1)],
      requests: [
        approvalOf('a1', prompt: 'rm one'),
        approvalOf('a2', prompt: 'rm two'),
      ],
    );
    final row = tester.getRect(find.byType(ApprovalRow));
    expect(row.bottom, lessThanOrEqualTo(tester.getTopLeft(chat.composer).dy));
    expect(tester.getTopLeft(find.text('After')).dy, lessThan(row.top));
    expectOne(find.text('rm one'));
    expectNone(find.text('rm two'));

    await tap(tester, find.text('Approve'));
    expect(chat.actions, ['respond a1 accept']);
    await chat.emit(.requestResolved, requestId: 'a1');
    expectNone(find.text('rm one'));
    expectOne(find.text('rm two'));
  });

  testWidgets('a restricted thread still takes answers to a running turn', (
    tester,
  ) async {
    const blocked = 'This thread can’t continue in Liquid';
    void restrict(FakeAgentHost host) => host.session.mode = .supervised;
    Future<ChatBench> asking(BridgeRequest request) => showChat(
      tester,
      turns: [runningTurn(1)],
      requests: [request],
      prepare: restrict,
    );

    var chat = await asking(approvalOf('a1'));
    expectOne(find.text(blocked));
    expectNone(chat.composer);
    await tap(tester, find.text('Approve'));
    expect(chat.actions, ['respond a1 accept']);

    chat = await asking(
      questionsOf('q1', [
        questionOf('q', 'Which database?', options: ['SQLite', 'Postgres']),
      ]),
    );
    expectOne(find.byType(QuestionCard));
    await chat.emit(.requestResolved, requestId: 'q1');
    expectNone(find.byType(QuestionCard));
    expectOne(find.text(blocked));

    await tap(tester, find.byType(StopButton));
    expect(chat.actions, contains('stop'));
    await chat.setTurns([turnOf(1)]);
    expectNone(find.byType(StopButton));

    chat.host.session.mode = .fullAccess;
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await tester.pumpAndSettle();
    expectNone(find.text(blocked));
    expectOne(chat.composer);
  });

  testWidgets('an approval names its kind and warning, and Approve, Decline '
      'and each option under More send exactly their own answer', (
    tester,
  ) async {
    var chat = await showRunning(
      tester,
      requests: [
        approvalOf(
          'a1',
          options: const [
            BridgeApprovalOption(decision: 'decline', label: 'Decline'),
            BridgeApprovalOption(
              decision: 'accept',
              label: 'Approve',
              warning: 'Runs outside the project',
            ),
          ],
        ),
      ],
    );
    expectOne(find.text('Command approval'));
    expectOne(find.text('rm -rf build'));
    await tap(tester, find.byTooltip('Runs outside the project'));
    expect(chat.actions, ['respond a1 accept']);

    chat = await showRunning(tester, requests: [approvalOf('a1')]);
    await repeatOn(tester, find.widgetWithText(PrimaryButton, 'Approve'));
    expect(chat.actions, isEmpty);

    for (final (labels, answer) in [
      (['Decline'], 'decline'),
      (['Approve'], 'accept'),
      (['More', 'Always allow this thread'], 'acceptForSession'),
      (['More', 'Cancel'], 'cancel'),
    ]) {
      chat = await showRunning(tester, requests: [approvalOf('a1')]);
      for (final label in labels) {
        await tap(tester, find.text(label));
      }
      expect(chat.actions, ['respond a1 $answer']);
    }
  });

  testWidgets('an approval shows once its request opens, even before its item '
      'names the request, and leaves Settings and pushed pages open', (
    tester,
  ) async {
    final chat = await showRunning(tester);
    await chat.emit(.itemStarted, turn: 1, item: item(12, .approvalRequest));
    await chat.emit(.requestOpened, request: approvalOf('a1'));
    expectOne(find.text('Command approval'));

    await chat.press(.comma);
    await chat.emit(.requestOpened, request: approvalOf('a2'));
    expectOne(find.byType(SettingsDialog));
    Navigator.of(
      tester.element(find.byType(AgentShell)),
    ).push(MaterialPageRoute<void>(builder: (_) => const Text('Pushed page')));
    await tester.pumpAndSettle();
    await chat.emit(.requestOpened, request: approvalOf('a3'));
    expectOne(find.text('Pushed page'));
  });

  testWidgets('a running turn shows its time, or what it waits for, until it '
      'ends', (tester) async {
    for (final (requests, label) in [
      ([approvalOf('a1')], 'Waiting for approval'),
      (
        [
          questionsOf('q1', [questionOf('scope', 'Which scope?')]),
        ],
        'Waiting for input',
      ),
      (const <BridgeRequest>[], 'Working for 1m 30s'),
    ]) {
      final chat = await showRunning(tester, requests: requests);
      expectOne(
        find.descendant(
          of: find.byType(WorkingRow),
          matching: find.text(label),
        ),
      );
      chat.session.turnList = [turnOf(1)];
      await chat.emit(.turnCompleted, turn: 1);
      expectNone(find.byType(WorkingRow));
    }
  });

  testWidgets('questions step through their answers, Previous returns to an '
      'answered one, and they submit together', (tester) async {
    final chat = await showChat(
      tester,
      requests: [
        questionsOf('q1', [
          const BridgeQuestion(
            id: 'scope',
            header: 'scope',
            question: 'Which scope?',
            options: ['Small', 'Large'],
            descriptions: ['Only the login flow', ''],
            multiSelect: false,
            custom: true,
          ),
          questionOf(
            'style',
            'Which styles?',
            options: ['Plain', 'Bold'],
            multiSelect: true,
          ),
        ]),
      ],
    );
    await tester.pump(const Duration(milliseconds: 500));
    Future<void> choose(String option) async {
      await tester.ensureVisible(find.text(option));
      await tester.tap(find.text(option));
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();
    }

    await choose('Small');
    expectOne(find.text('2/2'));
    expectOne(find.text('Which styles?'));
    await tap(tester, find.text('Previous'));
    expectOne(find.text('Only the login flow'));
    await choose('Small');
    await choose('Plain');
    await choose('Bold');
    await tap(tester, find.text('Submit answers'));
    expect(chat.actions, ['answer q1 scope=Small style=Plain+Bold']);
  });

  testWidgets('a typed answer stays with its question when Previous and Next '
      'return to it', (tester) async {
    await showChat(
      tester,
      requests: [
        questionsOf('q1', [
          questionOf('scope', 'Which scope?'),
          questionOf('style', 'Which styles?'),
        ]),
      ],
    );
    await tester.pump(const Duration(milliseconds: 500));
    final answer = find.byKey(const Key('answer'));
    await tester.enterText(answer, 'Whole repo');
    await tester.pump();
    await tap(tester, find.text('Next question'));
    await tester.enterText(answer, 'Docs only');
    await tap(tester, find.text('Previous'));
    expectOne(find.text('Whole repo'));
    await tap(tester, find.text('Next question'));
    expectOne(find.text('Docs only'));
  });
}
