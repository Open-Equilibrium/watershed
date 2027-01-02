import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agent_ask.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/icons.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

import 'package:liquid/src/rust/third_party/meta_harness_core/thread_state.dart';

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

  testWidgets('a receipt stays with its turn when an id returns', (
    tester,
  ) async {
    final chat = await showChat(
      tester,
      transcript: [
        userMessage(1, 'First build'),
        chatItem(
          item(13, .approvalRequest, requestId: 'a1', ended: true),
          1,
          '',
        ),
        userMessage(2, 'Second build'),
      ],
      turns: [runningTurn(2)],
      requests: [
        BridgeRequest(
          id: 'a1',
          turn: 2,
          approval: approvalOf('a1', prompt: 'second command').approval,
          questions: const [],
        ),
      ],
    );
    await tap(tester, find.text('Approve'));
    expect(chat.actions, ['respond a1 accept']);
    expectOne(find.textContaining('Approval · Answered', findRichText: true));
  });

  testWidgets('another thread can reuse an approval id without inheriting '
      'the command or its decision', (tester) async {
    final chat = await showRunning(
      tester,
      requests: [approvalOf('a1', prompt: 'first command')],
    );
    await tap(tester, find.text('Approve'));
    final other = FakeSession(id: 'thread-2')
      ..current = snapshotOf(
        transcript: [
          userMessage(1, 'Another build'),
          chatItem(
            item(13, .approvalRequest, requestId: 'a1', ended: true),
            1,
            '',
          ),
        ],
      );
    await chat.open('thread-2', other);
    expectOne(find.textContaining('Approval · Answered', findRichText: true));
    expectNone(find.textContaining('first command', findRichText: true));
  });

  testWidgets('a replaced request cannot be approved from the old prompt', (
    tester,
  ) async {
    final chat = await showRunning(
      tester,
      requests: [approvalOf('a1', prompt: 'first command')],
    );
    final old = tester.widget<PrimaryButton>(
      find.widgetWithText(PrimaryButton, 'Approve'),
    );
    await chat.emit(
      .requestOpened,
      request: approvalOf('a1', prompt: 'other command'),
    );
    expectOne(find.text('other command'));
    expectNone(find.text('first command'));
    old.onPressed!();
    await tester.pumpAndSettle();
    expect(chat.actions, isEmpty);
  });

  testWidgets('a repeated prompt can still be answered', (tester) async {
    final chat = await showRunning(tester, requests: [approvalOf('a1')]);
    await chat.emit(.requestOpened, request: approvalOf('a1'));
    await tap(tester, find.text('Approve'));
    expect(chat.actions, ['respond a1 accept']);
  });

  testWidgets('a changed question starts with an empty answer', (tester) async {
    BridgeRequest ask(String text) =>
        questionsOf('q1', [questionOf('q', text)]);
    final chat = await showRunning(tester, requests: [ask('Which size?')]);
    final answer = find.byKey(const Key('answer'));
    await tester.enterText(answer, 'small');
    await chat.emit(.requestOpened, request: ask('Which address?'));
    expectOne(find.text('Which address?'));
    expect(chat.state.composerDrafts.composer.text, contains('small'));
    expect(tester.widget<TextField>(answer).controller!.text, isEmpty);
    expect(chat.actions, isEmpty);
  });

  testWidgets('a changed request gets its own fields', (tester) async {
    final chat = await showRunning(tester, requests: [secretOf('s1')]);
    await chat.emit(
      .requestOpened,
      request: secretOf(
        's1',
        fields: const [
          BridgeSecretField(
            name: 'OTHER',
            label: 'Other field',
            secret: true,
            optional: true,
          ),
          BridgeSecretField(
            name: 'NAME',
            label: 'New field',
            secret: false,
            optional: false,
          ),
        ],
      ),
    );
    expectOne(find.text('New field'));
    expect(chat.actions, isEmpty);
  });

  testWidgets('an answer that fails is told in its card, and the same button '
      'sends it again', (tester) async {
    final chat = await showRunning(tester, requests: [approvalOf('a1')]);
    chat.session.failures['respond a1'] = StateError(
      'The connection ended before it answered.',
    );
    await tap(tester, find.text('Approve'));
    final told = inside(
      find.byType(AgentAskCard),
      find.textContaining('did not answer'),
    );
    expectOne(told);
    chat.session.failures.clear();
    await tap(tester, find.text('Approve'));
    expectNone(told);
    expect(chat.actions, ['respond a1 accept', 'respond a1 accept']);
  });

  testWidgets('a submitted answer is locked until resolution', (tester) async {
    final chat = await showRunning(
      tester,
      requests: [
        questionsOf('q1', [questionOf('scope', 'Which scope?')]),
      ],
    );
    final answer = find.byKey(const Key('answer'));
    await tester.enterText(answer, 'Docs only');
    await tester.pump(answerStands);
    await tap(tester, find.text('Submit answer'));
    expect(chat.actions, ['answer q1 scope=Docs only']);
    expect(tester.widget<TextField>(answer).readOnly, isTrue);
    await chat.emit(.requestResolved, requestId: 'q1');
    expectNone(answer);
  });

  testWidgets('a typed answer whose question is withdrawn becomes the draft '
      'and is not sent', (tester) async {
    final chat = await showRunning(
      tester,
      requests: [
        questionsOf('q1', [questionOf('style', 'Which style?')]),
      ],
    );
    final answer = find.byKey(const Key('answer'));
    await tester.enterText(answer, 'Plain');
    await chat.emit(.requestResolved, requestId: 'q1');
    expectNone(answer);
    expect(chat.state.composerDrafts.composer.text, 'Plain');
    expect(chat.actions, isEmpty);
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
    expectOne(find.byType(AgentAskCard));
    await chat.emit(.requestResolved, requestId: 'q1');
    expectNone(find.byType(AgentAskCard));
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

  testWidgets('an approval names its kind and warning, and every answer sends '
      'exactly its own decision', (tester) async {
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
    expectOne(find.textContaining('Runs outside the project'));

    chat = await showRunning(
      tester,
      requests: [approvalOf('a1', options: const [])],
    );
    expectNone(find.text('Approve'));
    expectOne(find.textContaining('cannot read the answers'));
    await tap(tester, find.text('Decline'));
    expect(chat.actions, ['respond a1 decline']);

    chat = await showRunning(tester, requests: [approvalOf('a1')]);
    await tester.pump(answerStands);
    await repeatOn(tester, find.widgetWithText(PrimaryButton, 'Approve'));
    expect(chat.actions, isEmpty);

    final more = find.byTooltip('More approval options');
    for (final (steps, answer) in [
      ([find.text('Decline')], 'decline'),
      ([find.text('Approve')], 'accept'),
      ([more, find.text('Always allow this session')], 'acceptForSession'),
      ([more, find.text('Cancel')], 'cancel'),
    ]) {
      chat = await showRunning(tester, requests: [approvalOf('a1')]);
      for (final step in steps) {
        await tap(tester, step);
      }
      expect(chat.actions, ['respond a1 $answer']);
    }
  });

  testWidgets('questions step through their answers, Previous returns to an '
      'answered one, and they submit together', (tester) async {
    final chat = await showChat(
      tester,
      requests: [
        questionsOf('q1', [
          questionOf('scope', 'Which scope?', options: ['Small', 'Large']),
          questionOf(
            'style',
            'Which styles?',
            options: ['Plain', 'Bold'],
            multiSelect: true,
          ),
        ]),
      ],
    );
    Future<void> choose(String option) async {
      await tester.pump(answerStands);
      await tester.ensureVisible(find.text(option));
      await tester.tap(find.text(option));
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();
    }

    await choose('Small');
    await tap(tester, find.text('Previous'));
    await choose('Large');
    await choose('Plain');
    await choose('Bold');
    await tap(tester, find.text('Submit answers'));
    expect(chat.actions, ['answer q1 scope=Large style=Plain+Bold']);
  });

  testWidgets('what waits elsewhere stands on the composer, opens into one '
      'list and is answered there, one row at a time', (tester) async {
    final other = FakeSession(id: 'thread-2')
      ..current = snapshotOf(requests: [approvalOf('b1', prompt: 'rm far')]);
    final chat = await showChat(
      tester,
      threads: [
        threadOf('thread-1', title: 'Fix login'),
        threadOf('thread-2', title: 'Import', state: .pendingApproval),
        threadOf('thread-3', title: 'Compare', state: .awaitingInput),
      ],
      transcript: [userMessage(1, 'Go')],
      prepare: (host) => host.sessions['thread-2'] = other,
    );
    expectOne(find.text('2 wait for you'));
    await tap(tester, find.byKey(const Key('waiting asks')));
    expectNone(find.text('Approve'));
    await tap(tester, find.textContaining('Import', findRichText: true).last);
    expectOne(find.text('rm far'));
    expect(chat.state.thread.key.thread, 'thread-1');
    await tap(tester, find.text('Approve'));
    expect(ChatBench.actionsOf(other), contains('respond b1 accept'));
    expect(ChatBench.actionsOf(other), isNot(contains('visit')));
    other.emit(event(.requestResolved, 1, requestId: 'b1'));
    await tester.pumpAndSettle();
    expectNone(find.text('Approve'));
  });

  testWidgets('an answer under way turns every other answer off, and a failure '
      'whose card is gone is told with its thread', (tester) async {
    final chat = await showChat(
      tester,
      threads: [threadOf('thread-1', title: 'Fix login')],
      transcript: [userMessage(1, 'Run the build')],
      requests: [approvalOf('a1')],
    );
    final answered = chat.session.gates['respond a1'] = Completer<void>();
    chat.session.failures['respond a1'] = StateError('refused');
    await press(tester, find.text('Approve'));
    await tester.pumpAndSettle();
    final thread = chat.state.thread;
    expect(
      await thread.respond(thread.requests.value.single, 'decline'),
      isNotNull,
    );
    expect(chat.actions, ['respond a1 accept']);
    expect(tester.takeException(), isNull);
    await tap(tester, find.byIcon(LucideIcons.ellipsis).last);
    expectNone(find.text('Cancel'));

    await chat.emit(.requestResolved, requestId: 'a1');
    expectNone(find.byType(AgentAskCard));
    answered.complete();
    await tester.pumpAndSettle();
    final told = chat.state.notices.value.single.text;
    expect(told, allOf(contains('Fix login'), contains('refused')));
  });

  testWidgets('the next question waits before a digit answers it, and a digit '
      'only shows an option that is out of sight', (tester) async {
    final options = [for (var at = 1; at <= 9; at++) 'Choice $at'];
    final chat = await showChat(
      tester,
      size: const Size(700, 560),
      transcript: [userMessage(1, 'Go')],
      requests: [
        questionsOf('q1', [
          questionOf('one', 'Which first?', options: options),
          questionOf('two', 'Which second?', options: options),
        ]),
      ],
    );
    expectNone(find.byTooltip('Fold the question'));
    await tester.pump(const Duration(milliseconds: 600));
    await tester.sendKeyEvent(.digit9);
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expectOne(find.text('Which first?'));
    expectOne(find.text('Choice 9').hitTestable());

    await tester.sendKeyEvent(.digit9);
    await tester.pump(const Duration(milliseconds: 210));
    expectOne(find.text('Which second?'));
    await tester.sendKeyEvent(.digit1);
    await tester.pump(const Duration(milliseconds: 210));
    expect(chat.actions, isEmpty);
  });

  testWidgets('the last act is the answer: a choice puts typed text into the '
      'draft, and text typed after a choice replaces it', (tester) async {
    final chat = await showChat(
      tester,
      requests: [
        questionsOf('q1', [
          questionOf('keep', 'Delete it?', options: ['Yes', 'No']),
        ]),
      ],
    );
    final answer = find.byKey(const Key('answer'));
    String text() => tester.widget<TextField>(answer).controller!.text;
    final chosen = find.byWidgetPredicate(
      (widget) => widget is Semantics && widget.properties.checked == true,
    );
    await tester.pump(answerStands);
    await tester.tap(find.text('No'));
    await tester.pump();
    expectOne(chosen);
    await tester.enterText(answer, 'yes but keep logs');
    await tester.pump(const Duration(milliseconds: 300));
    expect(chat.actions, isEmpty);
    expectNone(chosen);

    await tester.tap(find.text('No'));
    await tester.pump();
    expect(text(), isEmpty);
    expectOne(chosen);
    await tester.pump(const Duration(milliseconds: 300));
    expect(chat.actions, ['answer q1 keep=No']);
    expect(chat.state.composerDrafts.composer.text, 'yes but keep logs');
  });

  testWidgets('a question is answered in a window of 400 × 360', (
    tester,
  ) async {
    final chat = await showChat(
      tester,
      requests: [
        questionsOf('q1', [
          questionOf('scope', 'Which scope?', options: ['Small', 'Large']),
        ]),
      ],
      size: const Size(400, 360),
    );
    for (final choice in ['Large', 'Submit answer']) {
      await tester.ensureVisible(find.text(choice));
      await tester.pump(answerStands);
      await tap(tester, find.text(choice));
    }
    expect(chat.actions, ['answer q1 scope=Large']);
  });

  testWidgets('a very long command is shown whole, whatever stands in it, and '
      'lays out only what is in sight', (tester) async {
    final long = 'rm START ${'🙂' * 60000}<U+202E>${'x' * 60001} END';
    await showRunning(tester, requests: [approvalOf('a1', prompt: long)]);
    expect(tester.takeException(), isNull);
    final command = find.byKey(const Key('ask command'));
    String shown() => [
      for (final text in tester.widgetList<EditableText>(
        inside(command, find.byType(EditableText)),
      ))
        text.controller.text,
    ].join();
    expect(shown(), startsWith('rm START'));
    expect(shown().length, lessThan(40000));
    expectOne(find.textContaining('Scroll to read all of it.'));
    final scroll = tester.state<ScrollableState>(
      inside(command, find.byType(Scrollable)).first,
    );
    for (var steps = 0; steps < 50; steps++) {
      scroll.position.jumpTo(scroll.position.maxScrollExtent);
      await tester.pump();
    }
    expect(shown(), endsWith('x END'));
    expect(tester.takeException(), isNull);
  });

  group('the list', () {
    late FakeSession other;

    Future<ChatBench> list(
      WidgetTester tester, {
      List<BridgeRequest> requests = const [],
      List<BridgeTranscriptItem> transcript = const [],
      ThreadState state = .awaitingInput,
    }) async {
      other = FakeSession(id: 'thread-2')
        ..current = snapshotOf(requests: requests, transcript: transcript);
      final chat = await showChat(
        tester,
        threads: [
          threadOf('thread-1', title: 'Fix login'),
          threadOf('thread-2', title: 'Import', state: state),
        ],
        transcript: [userMessage(1, 'Go')],
        prepare: (host) => host.sessions['thread-2'] = other,
      );
      await tap(tester, find.byKey(const Key('waiting asks')));
      await tap(tester, find.textContaining('Import', findRichText: true).last);
      return chat;
    }

    testWidgets('Enter answers from the question and its field only, and '
        'presses the button it is on however tall the card', (tester) async {
      final options = [for (var at = 1; at <= 30; at++) 'Choice $at'];
      final requests = [
        questionsOf('q1', [questionOf('scope', 'Which?', options: options)]),
      ];
      final answer = find.byKey(const Key('answer'));
      Future<Set<String>> enterOn(Finder? target) async {
        await list(
          tester,
          requests: requests,
          transcript: [userMessage(1, 'Go')],
        );
        await tester.pump(answerStands);
        await tester.enterText(answer, 'Only the import');
        await tester.pump();
        if (target != null) await tabTo(tester, target);
        for (var tries = 0; tries < 2; tries++) {
          await tester.pump(answerStands);
          await tester.sendKeyEvent(.enter);
          await tester.pumpAndSettle();
        }
        return {
          for (final call in ChatBench.actionsOf(other))
            if (call.contains('q1')) call,
        };
      }

      const typed = {'answer q1 scope=Only the import'};
      expect(await enterOn(find.widgetWithText(SecondaryButton, 'Dismiss')), {
        'dismiss q1',
      });
      expect(await enterOn(find.widgetWithText(InkWell, 'Choice 2')), {
        'answer q1 scope=Choice 2',
      });
      expect(await enterOn(null), typed);
      final submit = find.widgetWithText(PrimaryButton, 'Submit answer');
      expect(await enterOn(submit), typed);
      final open = find.widgetWithText(GhostButton, 'Open thread');
      expect(await enterOn(open), isEmpty);
    });

    testWidgets('keeps an unsent answer as the draft of its thread and a '
        'secret nowhere', (tester) async {
      final chat = await list(
        tester,
        requests: [
          questionsOf('q1', [questionOf('scope', 'Which scope?')]),
          secretOf('s1'),
        ],
      );
      await tester.enterText(
        find.byKey(const Key('answer')),
        'Only the import',
      );
      other.emit(
        event(.requestOpened, 1, request: approvalOf('a1', prompt: 'rm far')),
      );
      await tester.pumpAndSettle();
      await tap(
        tester,
        find.textContaining('API token', findRichText: true).first,
      );
      final secret = inside(find.byType(AgentAskCard), find.byType(TextField));
      await tester.enterText(secret, 'ghp_secret');
      await tester.pump();
      expect(
        tester.widget<PrimaryButton>(find.byType(PrimaryButton)).onPressed,
        isNotNull,
      );
      await tap(tester, find.byKey(const Key('waiting asks')));
      await chat.open('thread-2', other);
      expect(chat.state.composerDrafts.composer.text, isEmpty);
      expectOne(find.text('Only the import'));
    });

    testWidgets('asks nothing of a lost host, and shows what it asks now once '
        'it is back', (tester) async {
      FakeAgentHost studio(String prompt) => FakeAgentHost()
        ..environment = 'studio'
        ..threadList = [
          threadOf('thread-9', title: 'Far', state: .pendingApproval),
        ]
        ..sessions['thread-9'] = (FakeSession(id: 'thread-9')
          ..current = snapshotOf(requests: [approvalOf('a1', prompt: prompt)]));
      final chat = await list(
        tester,
        state: .pendingApproval,
        requests: [approvalOf('a0')],
      );
      await chat.state.addHost('studio', studio('rm old'));
      await tester.pumpAndSettle();
      await tap(tester, find.textContaining('Far', findRichText: true).last);
      expectOne(find.text('rm old'));
      chat.state.failHost('studio', 'The connection ended.');
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);

      final back = studio('rm new');
      await chat.state.addHost('studio', back);
      await tester.pumpAndSettle();
      expectOne(find.text('rm new'));
      expectNone(find.text('rm old'));
      await tap(tester, find.text('Approve'));
      expect(
        ChatBench.actionsOf(back.sessions['thread-9']!),
        contains('respond a1 accept'),
      );
    });

    testWidgets('offers no approval for a whole project', (tester) async {
      await list(
        tester,
        state: .pendingApproval,
        requests: [
          approvalOf(
            'a1',
            options: const [
              BridgeApprovalOption(
                decision: 'decline',
                label: 'Decline',
                warning: 'Stops the build',
              ),
              BridgeApprovalOption(
                decision: 'acceptAlways',
                label: 'Always allow',
                forProject: true,
              ),
              BridgeApprovalOption(decision: 'accept', label: 'Approve'),
            ],
          ),
        ],
      );
      expectOne(find.textContaining('Command approval', findRichText: true));
      expectOne(find.textContaining('Stops the build'));
      expectNone(find.byTooltip('More approval options'));
    });
  });

  testWidgets('a typed answer stays with its question', (tester) async {
    final chat = await showChat(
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
    String current() => tester.widget<TextField>(answer).controller!.text;
    await tester.enterText(answer, 'Whole repo');
    await tester.pump();
    await tap(tester, find.text('Next question'));
    await tester.enterText(answer, 'Docs only');
    await tester.pump();
    await tap(tester, find.text('Previous'));
    expect(current(), 'Whole repo');
    final session = chat.session;
    await chat.open('thread-2', FakeSession()..current = session.current);
    expect(current(), isEmpty);
    await chat.open('thread-1', session);
    expect(current(), 'Whole repo');
    await tester.pump(const Duration(milliseconds: 500));
    await tap(tester, find.text('Next question'));
    expect(current(), 'Docs only');
    await chat.emit(.requestResolved, requestId: 'q1');
    await chat.emit(
      .requestOpened,
      request: questionsOf('q1', [questionOf('scope', 'Again?')]),
    );
    expect(current(), isEmpty);
  });

  testWidgets('a fresh approval ignores rapid clicks and keyboard activation', (
    tester,
  ) async {
    final chat = await showRunning(tester, requests: [approvalOf('a')]);
    final approve = find.text('Approve');
    await tap(tester, approve);
    await chat.emit(.requestResolved, requestId: 'a');
    await chat.emit(.requestOpened, request: approvalOf('b'));
    await tester.tapAt(tester.getCenter(approve));
    await tester.pump();
    expect(chat.actions, ['respond a accept']);
    Focus.of(tester.element(approve)).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(.enter);
    await tester.pump();
    expect(chat.actions, ['respond a accept']);
    await tester.pump(answerStands);
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(chat.actions, ['respond a accept', 'respond b accept']);
  });
}
