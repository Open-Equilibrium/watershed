import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/browser_tab.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/agent/pull_requests_page.dart';
import 'package:liquid/src/agent/session_card.dart';
import 'package:liquid/src/agent/start_page.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/issues_page.dart';
import 'package:liquid/src/agent/usage_page.dart';
import 'package:liquid/src/agent/workflows_page.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/diff/diff_panel.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/terminal.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';

import 'card_harness.dart';
import 'fake_backend.dart';
import 'fake_browser.dart';
import 'focus_kit.dart';

void main() {
  late FakeAgentHost project;
  late SessionState state;
  var sequence = 0;

  setUp(() {
    SectionMarkdown.read = plainMarkdown;
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  Future<void> show(
    WidgetTester tester, {
    List<BridgeTranscriptItem> transcript = const [],
    List<BridgeTurn> turns = const [],
    List<BridgeRequest> requests = const [],
    Size size = const Size(1600, 900),
    bool builtIn = false,
    List<BridgeThreadSummary> threads = const [],
    List<BridgeProjectScript> scripts = const [],
    ChatSettingsController? chat,
    BrowserEngineFactory? browser,
  }) async {
    await tester.binding.setSurfaceSize(size);
    sequence = 0;
    project = FakeAgentHost()..threadList = threads;
    project.session
      ..current = snapshotOf(
        transcript: transcript,
        turns: turns,
        requests: requests,
      )
      ..turnList = turns
      ..chosen = choiceOf('claude-opus-5-5')
      ..sessionTitle = 'Login work'
      ..isBuiltIn = builtIn
      ..scriptList = scripts;
    state = SessionState(project);
    await state.open('thread-1', root: acmeRoot);
    await pumpApp(
      tester,
      AgentShell(
        state: state,
        parseDiff: parsePatch,
        chatSettings: chat,
        browserEngine: browser,
      ),
    );
  }

  Future<void> emit(
    WidgetTester tester,
    BridgeEvent Function(int) build,
  ) async {
    project.session.emit(build(++sequence));
    await tester.pumpAndSettle();
  }

  bool focused(WidgetTester tester, Key key) =>
      tester.widget<TextField>(find.byKey(key)).focusNode?.hasFocus ?? false;

  Future<void> read(WidgetTester tester) =>
      tester.pump(const Duration(milliseconds: 500));

  String composerText(WidgetTester tester) => tester
      .widget<TextField>(find.byKey(const Key('composer')))
      .controller!
      .text;

  Future<void> typeInComposer(WidgetTester tester, String text) async {
    await tester.enterText(find.byKey(const Key('composer')), text);
    await tester.pumpAndSettle();
  }

  List<String> actions() => [
    for (final call in project.session.calls)
      if (!call.startsWith('changes')) call,
  ];

  Future<TestGesture> hover(WidgetTester tester, Finder finder) async {
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: tester.getCenter(finder));
    addTearDown(mouse.removePointer);
    await tester.pumpAndSettle();
    return mouse;
  }

  Future<void> chord(
    WidgetTester tester,
    LogicalKeyboardKey key, {
    bool option = false,
    bool shift = false,
  }) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    if (option) await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(key);
    if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    if (option) await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
  }

  BridgeTurn running(int number) =>
      turnOf(number, status: BridgeTurnStatus.running);

  List<BridgeTranscriptItem> researching() => [
    chatItem(
      item(
        1,
        BridgeItemKind.taskList,
        steps: [
          step('Plan research', BridgeStepStatus.completed),
          step('Explore', BridgeStepStatus.running),
          step('Explore › scraper-1', BridgeStepStatus.running),
          step('Explore › scraper-2', BridgeStepStatus.completed),
          step('Write report', BridgeStepStatus.pending),
        ],
      ),
      1,
      '',
    ),
  ];

  testWidgets('the Thread menu offers New thread with Liquid AI', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
    try {
      await show(tester);

      final bar = tester.widget<PlatformMenuBar>(find.byType(PlatformMenuBar));
      final thread = bar.menus.whereType<PlatformMenu>().firstWhere(
        (menu) => menu.label == 'Thread',
      );
      expect(
        thread.menus.whereType<PlatformMenuItem>().map((item) => item.label),
        contains('New thread with Liquid AI'),
      );
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('a thread of the built-in agent names Liquid AI in its header', (
    tester,
  ) async {
    await show(tester, builtIn: true);

    expectOne(
      find.descendant(
        of: find.byKey(const Key('session-header')),
        matching: find.text('Liquid AI'),
      ),
    );
  });

  testWidgets('the header names the session, and a reply streams '
      'in', (tester) async {
    await show(tester);
    expect(find.text('Login work'), findsWidgets);
    expect(find.text('acme-api'), findsWidgets);
    expect(find.text('Claude Opus 5.5'), findsWidgets);
    await emit(
      tester,
      (seq) => event(
        BridgeEventKind.itemStarted,
        seq,
        turn: 1,
        item: item(7, BridgeItemKind.assistantMessage),
      ),
    );
    for (final text in ['Hel', 'lo']) {
      await emit(
        tester,
        (seq) => event(
          BridgeEventKind.contentDelta,
          seq,
          item: item(7, BridgeItemKind.assistantMessage),
          text: text,
        ),
      );
    }
    expectOne(find.text('Hello'));
  });

  testWidgets('Submit sends and clears the composer, and a held Enter sends '
      'nothing', (tester) async {
    await show(tester);
    expect(
      tester
          .widget<PrimaryButton>(
            find.widgetWithText(PrimaryButton, 'Submit message'),
          )
          .onPressed,
      isNull,
      reason: 'nothing to send yet',
    );
    await typeInComposer(tester, 'Fix login');
    await tap(tester, find.text('Submit message'));
    expect(actions(), ['send Fix login']);
    expect(composerText(tester), isEmpty);

    await show(tester, turns: [running(1)]);
    await typeInComposer(tester, 'Use the faster API');
    await tester.sendKeyRepeatEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(composerText(tester), 'Use the faster API');
    expect(actions(), isEmpty);
  });

  testWidgets('a send that fails keeps the typed prompt in the composer', (
    tester,
  ) async {
    await show(tester);
    await chord(tester, LogicalKeyboardKey.keyN);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    state.model.value = null;
    await typeInComposer(tester, 'Hello agent');
    await tap(tester, find.text('Submit message'));
    expectOne(find.text('No model is available.'));
    expect(composerText(tester), 'Hello agent');
  });

  testWidgets('while the agent runs, Enter steers it, ⌘⏎ queues a follow-up, '
      'and Stop generation stops it', (tester) async {
    await show(tester, turns: [running(1)]);
    await typeInComposer(tester, 'Use the faster API');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(actions(), ['steer Use the faster API']);

    await typeInComposer(tester, 'Add a test');
    await chord(tester, LogicalKeyboardKey.enter);
    expect(actions().last, 'send Add a test');

    await tap(tester, find.text('Stop generation'));
    expect(actions(), ['steer Use the faster API', 'send Add a test', 'stop']);
  });

  testWidgets('the running Chat names its send button Steer, as T3 Code does', (
    tester,
  ) async {
    await show(tester, turns: [running(1)]);
    await typeInComposer(tester, 'Use the faster API');
    expectOne(find.text('Steer'));
  });

  testWidgets(
    'the running Chat names its send button Queue when Enter queues',
    (tester) async {
      await show(
        tester,
        turns: [running(1)],
        chat: ChatSettingsController(
          const ChatSettings(followUp: FollowUp.queue),
        ),
      );
      await typeInComposer(tester, 'Add a test');
      expectOne(find.text('Queue'));
    },
  );

  testWidgets('a queued message shows its place, Edit moves it to the '
      'composer, and it can be sent now or removed', (tester) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      turns: [
        running(1),
        turnOf(2, status: BridgeTurnStatus.queued, prompt: 'Add a test'),
      ],
    );
    expectOne(find.text('Queued message 1 of 1, not sent'));

    await tap(tester, find.text('Edit'));
    expect(composerText(tester), 'Add a test');
    await tap(tester, find.text('Cancel'));
    expectNone(find.text('Editing in the composer'));
    await tap(tester, find.text('Edit'));
    await typeInComposer(tester, 'Add two tests');
    await tap(tester, find.text('Update queued message'));
    expect(actions().last, 'edit 2 Add two tests');

    await tap(tester, find.text('Send now'));
    expect(actions().last, 'send now 2');
    await tap(tester, find.byTooltip('Remove from queue'));
    expect(actions().last, 'cancel 2');
  });

  testWidgets('a queued message that starts while it is edited is sent as a '
      'new message', (tester) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      turns: [
        running(1),
        turnOf(2, status: BridgeTurnStatus.queued, prompt: 'Add a test'),
      ],
    );
    await tap(tester, find.text('Edit'));
    project.session.turnList = [running(1), running(2)];
    await emit(
      tester,
      (seq) => event(BridgeEventKind.turnStarted, seq, turn: 2),
    );
    await typeInComposer(tester, 'Add a fix');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(actions().last, 'steer Add a fix');
  });

  testWidgets(
    '⌥↑ at the start of the composer edits the latest queued message',
    (tester) async {
      await show(
        tester,
        transcript: [userMessage(1, 'Run the build')],
        turns: [
          running(1),
          turnOf(2, status: BridgeTurnStatus.queued, prompt: 'Add a test'),
          turnOf(3, status: BridgeTurnStatus.queued, prompt: 'Add a fix'),
        ],
      );
      await chord(tester, LogicalKeyboardKey.keyL);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
      await tester.pumpAndSettle();
      expect(composerText(tester), 'Add a fix');
      expectOne(find.text('Editing in the composer'));
    },
  );

  testWidgets('⌘⌥⏎ sends the composer’s text in a new thread of the same '
      'project', (tester) async {
    await show(tester, transcript: [userMessage(1, 'Fix login')]);
    await chord(tester, LogicalKeyboardKey.keyL);
    await typeInComposer(tester, 'Write the release notes');
    await chord(tester, LogicalKeyboardKey.enter, option: true);
    expect(project.calls.last, startsWith('start Write the release notes'));
    expect(project.startRoots.last, acmeRoot);
    expect(composerText(tester), isEmpty);
  });

  testWidgets('⌘⇧⏎ sends the first queued message now', (tester) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      turns: [
        running(1),
        turnOf(2, status: BridgeTurnStatus.queued, prompt: 'Add a test'),
      ],
    );
    await chord(tester, LogicalKeyboardKey.keyL);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    expect(actions().last, 'send now 2');
  });

  testWidgets('Edit from here rewinds the chat and returns the prompt, and '
      'Revert files too also undoes the turn’s files', (tester) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Fix login')],
      turns: [turnOf(1, prompt: 'Fix login', files: 1, added: 1)],
    );
    project.session.revertedPrompt = 'Fix login';
    await hover(tester, find.text('Fix login'));
    await tap(tester, find.text('Edit from here'));
    expectOne(find.text('Edit from here?'));
    expect(
      find.text('Revert files too'),
      findsOneWidget,
      reason: 'the checkpoint is ready',
    );

    await tap(tester, find.text('Revert and keep changes'));
    expect(actions(), ['revert 1 files=false']);
    expect(composerText(tester), 'Fix login');

    await tap(tester, find.text('Edit from here'));
    await tap(tester, find.text('Revert files too'));
    await tap(tester, find.text('Revert files to before this turn…'));
    expectOne(find.text('Edit from here?'));
    await tap(tester, find.text('Revert files too'));
    expect(actions(), [
      'revert 1 files=false',
      'revert 1 files=true',
      'revert 1 files=true',
    ]);
  });

  testWidgets('Revert files too is offered only once the checkpoint is ready', (
    tester,
  ) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Fix login')],
      turns: [turnOf(1, prompt: 'Fix login', checkpoint: false)],
    );
    await hover(tester, find.text('Fix login'));
    await tap(tester, find.text('Edit from here'));
    expectNone(find.text('Revert files too'));
    await tap(tester, find.text('Revert and keep changes'));
    expect(actions(), ['revert 1 files=false']);
  });

  testWidgets('Edit from here restores the prompt before what was typed '
      'meanwhile', (tester) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Fix login')],
      turns: [turnOf(1, prompt: 'Fix login', files: 1, added: 1)],
    );
    project.session.revertedPrompt = 'Fix login';
    await hover(tester, find.text('Fix login'));
    await typeInComposer(tester, 'Also add a test');
    await tap(tester, find.text('Edit from here'));
    await tap(tester, find.text('Revert and keep changes'));
    expect(composerText(tester), 'Fix login\n\nAlso add a test');

    await typeInComposer(tester, 'Fix login');
    await tap(tester, find.text('Edit from here'));
    await tap(tester, find.text('Revert and keep changes'));
    expect(composerText(tester), 'Fix login', reason: 'not doubled');
  });

  testWidgets('a turn ends with its changes and Open diff; Fork from this '
      'response opens the new session it returns', (tester) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Fix login'), reply(1, 'Done')],
      turns: [turnOf(1, prompt: 'Fix login', files: 2, added: 5, removed: 1)],
    );
    for (final text in [
      '2 changed files',
      '+5',
      '−1',
      'Revert files to before this turn…',
    ]) {
      expectOne(find.text(text));
    }
    await tap(tester, find.text('Open diff'));
    expectOne(find.byType(DiffPanel));

    await show(
      tester,
      transcript: [userMessage(1, 'Fix login'), reply(1, 'Done')],
      turns: [turnOf(1, prompt: 'Fix login')],
    );
    await hover(tester, find.text('Done'));
    await tester.tap(find.text('Fork from this response'));
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 10)),
    );
    await tester.pumpAndSettle();
    expect(actions(), ['fork 1']);
    expect(project.calls, contains('open fork-of-thread-1'));
  });

  testWidgets('an approval names its kind and warning, Approve answers it, '
      'and More offers the options no button shows', (tester) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      requests: [
        approvalOf(
          'a1',
          prompt: 'rm -rf build',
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
    expectOne(find.text('Waiting for approval'));
    expectOne(find.byTooltip('Runs outside the project'));
    await tap(tester, find.text('Approve'));
    expect(actions(), ['respond a1 accept']);

    await show(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      requests: [approvalOf('a1')],
    );
    await tap(tester, find.text('More'));
    await tap(tester, find.text('Always allow this thread'));
    expect(actions(), ['respond a1 acceptForSession']);
  });

  testWidgets('questions step through their answers, Previous returns to an '
      'answered one, and they submit together', (tester) async {
    await show(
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
    await read(tester);

    await tester.tap(find.text('Small'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expectOne(find.text('2/2'));
    expectOne(find.text('Which styles?'));

    await tap(tester, find.text('Previous'));
    expectOne(find.text('Which scope?'));
    expectOne(find.text('Only the login flow'));

    await tester.tap(find.text('Small'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Plain'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Bold'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Bold'));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Submit answers'));
    expect(actions(), ['answer q1 scope=Small style=Plain+Bold']);
  });

  testWidgets('leaving a question cancels its delayed advance', (tester) async {
    await show(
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
    await read(tester);
    await tester.tap(find.text('Small'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Plain'));
    await tap(tester, find.text('Previous'));
    await tester.tap(find.text('Small'));
    await tester.pump();
    await tester.tap(find.text('Next question'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expectOne(find.text('Which styles?'));
    expect(actions(), isEmpty);
  });

  testWidgets('a question can be dismissed without answering it', (
    tester,
  ) async {
    await show(
      tester,
      requests: [
        questionsOf('q1', [questionOf('name', 'Your name')]),
      ],
    );
    await tap(tester, find.byTooltip('Close'));
    expect(actions(), isEmpty, reason: 'too early to answer');
    await read(tester);
    await tap(tester, find.byTooltip('Close'));
    expect(actions(), ['dismiss q1']);
  });

  testWidgets('⌘L focuses the composer, and ⌘N asks for the project of a new '
      'thread', (tester) async {
    await show(tester, transcript: [userMessage(1, 'Fix login')]);
    expect(focused(tester, const Key('composer')), isFalse);
    await chord(tester, LogicalKeyboardKey.keyL);
    expect(focused(tester, const Key('composer')), isTrue);
    await chord(tester, LogicalKeyboardKey.keyN);
    expectOne(find.byKey(const Key('project picker')));
    expectOne(find.byKey(const Key('project no project')));
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('project picker')));
    expectNone(find.text('Fix login'));
  });

  testWidgets('a running instance can be messaged from the task tree', (
    tester,
  ) async {
    await show(
      tester,
      transcript: researching(),
      turns: [turnOf(1, status: BridgeTurnStatus.running)],
    );
    expectOne(find.text('Tasks 2/5 · Explore'));
    expectNone(find.text('scraper-1'));

    await tap(tester, find.text('Tasks 2/5 · Explore'));
    expectOne(find.text('Plan research'));
    expectOne(find.text('scraper-2'));
    expectOne(find.text('Pending'));
    expect(find.text('Completed'), findsNWidgets(2));
    expectNone(find.text('Message'));

    final mouse = await hover(tester, find.text('scraper-1'));
    await tap(tester, find.text('Message'));
    expect(composerText(tester), '@scraper-1 ');

    await typeInComposer(tester, '@scraper-2 Look at Dart');
    await mouse.moveTo(tester.getCenter(find.text('Plan research')));
    await mouse.moveTo(tester.getCenter(find.text('scraper-1')));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Message'));
    expect(composerText(tester), '@scraper-1 Look at Dart');
  });

  testWidgets('a running instance is chosen by @ in the composer', (
    tester,
  ) async {
    await show(
      tester,
      transcript: researching(),
      turns: [turnOf(1, status: BridgeTurnStatus.running)],
    );
    await typeInComposer(tester, '@scr');
    expectOne(find.text('Running instances'));
    expectOne(find.text('scraper-1'));
    expect(find.text('scraper-2'), findsNothing, reason: 'it has finished');

    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(composerText(tester), '@scraper-1 ');
    expectNone(find.text('Running instances'));
    expect(
      actions().where((call) => call.startsWith(RegExp('send|steer'))),
      isEmpty,
    );

    await typeInComposer(tester, 'mail @scr');
    expectNone(find.text('Running instances'));
  });

  testWidgets(
    '@ lists the files that match the text after it, and Tab inserts the first',
    (tester) async {
      await show(tester);
      project.session.gitBackend.pathList = [
        BridgePathEntry(path: 'src/main.rs', directory: false, ignored: false),
        BridgePathEntry(
          path: 'docs/guide.md',
          directory: false,
          ignored: false,
        ),
      ];
      await typeInComposer(tester, '@main');
      expect(find.text('src/main.rs'), findsOneWidget);
      expect(find.text('docs/guide.md'), findsNothing);

      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      expect(composerText(tester), '@src/main.rs ');
    },
  );

  testWidgets(
    '\$ lists the skills that match the text after it, and Tab inserts the first',
    (tester) async {
      await show(tester);
      project.providerCatalog = const BridgeCatalog(
        commands: [],
        skills: [BridgeProviderSkill(name: 'deploy', description: 'Ship it')],
      );
      await typeInComposer(tester, '\$dep');
      expect(find.text('deploy'), findsOneWidget);

      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      expect(composerText(tester), '\$deploy ');
    },
  );

  testWidgets(
    '/ lists the commands that match the text after it, and Tab inserts the first',
    (tester) async {
      await show(tester);
      project.providerCatalog = const BridgeCatalog(
        commands: [
          BridgeSlashCommand(name: 'review', description: 'Review the diff'),
        ],
        skills: [],
      );
      await typeInComposer(tester, '/rev');
      expect(find.text('review'), findsOneWidget);

      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      expect(composerText(tester), '/review ');
    },
  );

  testWidgets('reasoning, tool calls and errors each show as their '
      'row', (tester) async {
    await show(
      tester,
      transcript: [
        chatItem(
          item(1, BridgeItemKind.reasoning, ended: true),
          1,
          'Weighing the options',
        ),
        chatItem(
          item(
            2,
            BridgeItemKind.commandExecution,
            tool: 'Bash',
            target: 'flutter test',
            ended: true,
            durationMs: 1234,
          ),
          1,
          '',
        ),
        chatItem(
          item(
            3,
            BridgeItemKind.fileChange,
            tool: 'Edit',
            target: 'lib/login.dart',
            ended: true,
            failed: true,
          ),
          1,
          '',
        ),
        chatItem(
          item(
            4,
            BridgeItemKind.dynamicToolCall,
            tool: 'Read',
            target: 'README.md',
          ),
          1,
          '',
        ),
        chatItem(
          item(5, BridgeItemKind.error, ended: true),
          1,
          '{"error":{"message":"Rate limited"}}',
        ),
        chatItem(
          item(6, BridgeItemKind.error, ended: true),
          1,
          'Plain failure',
        ),
      ],
    );
    expectOne(find.text('Thought'));
    await tap(tester, find.text('3 tool calls'));
    expectOne(find.textContaining('flutter test'));
    expectOne(find.text('1.2 s'));
    expectOne(find.byIcon(LucideIcons.check));
    expectOne(find.byIcon(LucideIcons.x));
    expectOne(find.byIcon(LucideIcons.loader));
    expectOne(find.text('Rate limited'));
    expectOne(find.text('Plain failure'));
  });

  testWidgets('consecutive tool calls collapse into one row that opens to each '
      'call', (tester) async {
    await show(
      tester,
      transcript: [
        chatItem(
          item(
            1,
            BridgeItemKind.commandExecution,
            tool: 'Bash',
            target: 'flutter test',
            ended: true,
            durationMs: 1234,
          ),
          1,
          '',
        ),
        chatItem(
          item(
            2,
            BridgeItemKind.dynamicToolCall,
            tool: 'Read',
            target: 'README.md',
          ),
          1,
          '',
        ),
      ],
    );
    expectNone(find.textContaining('flutter test'));
    expectOne(find.text('2 tool calls'));
    await tap(tester, find.text('2 tool calls'));
    expectOne(find.textContaining('flutter test'));
    expectOne(find.textContaining('README.md'));
    await tap(tester, find.text('2 tool calls'));
    expectNone(find.textContaining('flutter test'));
  });

  testWidgets(
    'info and warnings fade from the status bar after 6 s, an error stays until dismissed',
    (tester) async {
      await show(tester);
      state.notify(NoticeLevel.info, 'Path copied: /tmp/a');
      await tester.pump();
      expectOne(find.text('Path copied: /tmp/a'));
      await tester.pump(const Duration(seconds: 6));
      expectNone(find.text('Path copied: /tmp/a'));
      expectOne(find.text('● idle'));

      state.notify(NoticeLevel.warning, 'lint: 2 warnings');
      await tester.pump(const Duration(seconds: 6));
      expectNone(find.text('lint: 2 warnings'));

      state.notify(NoticeLevel.error, 'Could not save: disk full');
      await tester.pump(const Duration(minutes: 10));
      expectOne(find.text('Could not save: disk full'));
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expectNone(find.text('Could not save: disk full'));
    },
  );

  testWidgets(
    'a Chat still reading its transcript says Loading…, and the start page waits for it',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1600, 900));
      project = FakeAgentHost();
      final read = Completer<void>();
      project.session.gates['subscribe'] = read;
      state = SessionState(project);
      unawaited(state.open('thread-1', root: acmeRoot));
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: AgentShell(state: state, parseDiff: parsePatch),
        ),
      );
      await tester.pump(WsMetrics.motionPanel);
      expectOne(find.text('Loading…'));
      expectNone(find.byType(StartPage));

      read.complete();
      await tester.pumpAndSettle();
      expectNone(find.text('Loading…'));
      expectOne(find.byType(StartPage));
    },
  );

  testWidgets('notices show in the status bar until cleared, and their list '
      'closes on a click, outside, esc or a question', (tester) async {
    await show(tester);
    state.notify(NoticeLevel.info, 'Tests passed');
    state.notify(NoticeLevel.warning, 'lint: 2 warnings');
    state.notify(NoticeLevel.error, 'Could not branch: compacting');
    await tester.pumpAndSettle();
    expectOne(find.text('Could not branch: compacting'));
    expectOne(find.text('· 2 more'));
    expectOne(find.byIcon(LucideIcons.triangleAlert));

    final status = find.byKey(const Key('status'));
    Future<void> open() async {
      await tap(tester, status);
      expectOne(find.text('Notifications'));
    }

    await open();
    await tap(tester, find.text('lint: 2 warnings'));
    expect(
      find.byType(SelectableText),
      findsOneWidget,
      reason: 'an opened entry shows its whole text',
    );
    await tap(tester, find.text('Clear all'));
    expectNone(find.text('Notifications'));
    expectOne(find.text('● idle'));

    state.notify(NoticeLevel.warning, 'lint: 2 warnings');
    await open();
    await tap(tester, status);
    expectNone(find.text('Notifications'));

    await open();
    await tester.tapAt(const Offset(800, 200));
    await tester.pumpAndSettle();
    expectNone(find.text('Notifications'));

    await open();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(find.text('Notifications'));

    Focus.of(tester.element(status)).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expectOne(find.text('Notifications'));

    await emit(
      tester,
      (seq) =>
          event(BridgeEventKind.requestOpened, seq, request: approvalOf('a1')),
    );
    expectNone(find.text('Notifications'));
  });

  testWidgets(
    '⌘⇧B shows and hides the thread details, ⌘⌥B opens the right '
    'panel instead, and in a narrow window it is a popover that Escape closes',
    (tester) async {
      await show(tester);
      expectOne(find.byType(SessionCard));
      await chord(tester, LogicalKeyboardKey.keyB, option: true);
      expectOne(find.byType(DiffPanel));
      await chord(tester, LogicalKeyboardKey.keyB, option: true);
      expectNone(find.byType(DiffPanel));
      await chord(tester, LogicalKeyboardKey.keyB, shift: true);
      expectNone(find.byType(SessionCard));
      await chord(tester, LogicalKeyboardKey.keyB, shift: true);
      expectOne(find.byType(SessionCard));

      await show(
        tester,
        size: const Size(900, 900),
        transcript: [userMessage(1, 'Fix login')],
      );
      expectNone(find.byType(SessionCard));
      await chord(tester, LogicalKeyboardKey.keyB, shift: true);
      expectOne(find.byType(SessionCard));
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expectNone(find.byType(SessionCard));
    },
  );

  testWidgets('the thread details toggle fills with the accent while the card '
      'shows', (tester) async {
    await show(tester);
    final toggle = find.byKey(const Key('session-card-toggle'));
    expect(boxOf(tester, toggle).color, tester.element(toggle).ws.accentSubtle);
    await chord(tester, LogicalKeyboardKey.keyB, shift: true);
    expect(boxOf(tester, toggle).color, isNull);
  });

  testWidgets('the Chat has no tab strip, and ⌘1 to ⌘9 open the threads in '
      'sidebar order', (tester) async {
    await show(
      tester,
      threads: [
        threadOf('thread-1', title: 'Login work'),
        threadOf('thread-2', title: 'Search'),
        threadOf('thread-3', title: 'Docs'),
      ],
    );
    expectNone(find.text('Chat'));
    await chord(tester, LogicalKeyboardKey.digit3);
    expect(project.calls.last, 'open thread-3');
    await chord(tester, LogicalKeyboardKey.digit2);
    expect(project.calls.last, 'open thread-2');
    await chord(tester, LogicalKeyboardKey.digit9);
    expect(project.calls.last, 'open thread-2', reason: 'no ninth thread');
  });

  testWidgets('a thread row names its state as T3 Code’s row does: Approval '
      'for the open thread, Working while it runs, Done when it finished '
      'unseen', (tester) async {
    await show(
      tester,
      requests: [approvalOf('a1')],
      threads: [
        threadOf('thread-1', title: 'Login work', updatedMs: 1000),
        threadOf('thread-2', title: 'Search', running: true),
        threadOf(
          'thread-3',
          title: 'Docs',
          updatedMs: 2000,
          visitedMs: 1000,
          state: BridgeThreadState.completed,
        ),
        threadOf('thread-5', title: 'Build', state: BridgeThreadState.failed),
        threadOf(
          'thread-6',
          title: 'Sync',
          state: BridgeThreadState.connecting,
        ),
        threadOf('thread-7', title: 'Help', state: BridgeThreadState.waiting),
      ],
    );
    Finder row(String id) => find.byKey(Key('session-$id'));
    expectOne(
      find.descendant(of: row('thread-1'), matching: find.text('Approval')),
    );
    expectOne(
      find.descendant(of: row('thread-2'), matching: find.text('Working')),
    );
    expectOne(
      find.descendant(of: row('thread-3'), matching: find.text('Done')),
    );
    for (final (id, word) in [
      ('thread-5', 'Failed'),
      ('thread-6', 'Setting up'),
      ('thread-7', 'Waiting'),
    ]) {
      expectOne(find.descendant(of: row(id), matching: find.text(word)));
    }
  });

  testWidgets(
    'Chat queues Enter while the agent runs when its follow-ups queue, and the other key steers',
    (tester) async {
      await show(
        tester,
        turns: [running(1)],
        chat: ChatSettingsController(
          const ChatSettings(followUp: FollowUp.queue),
        ),
      );
      await typeInComposer(tester, 'Add a test');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(actions(), ['send Add a test']);

      await typeInComposer(tester, 'Use the faster API');
      await chord(tester, LogicalKeyboardKey.enter);
      expect(actions().last, 'steer Use the faster API');
    },
  );

  testWidgets('Hide successful tool calls keeps the failed ones', (
    tester,
  ) async {
    await show(
      tester,
      chat: ChatSettingsController(
        const ChatSettings(toolCalls: ToolCallVisibility.hideSuccessful),
      ),
      transcript: [
        chatItem(
          item(
            2,
            BridgeItemKind.commandExecution,
            tool: 'Bash',
            target: 'flutter test',
            ended: true,
            durationMs: 1234,
          ),
          1,
          '',
        ),
        chatItem(
          item(
            3,
            BridgeItemKind.fileChange,
            tool: 'Edit',
            target: 'lib/login.dart',
            ended: true,
            failed: true,
          ),
          1,
          '',
        ),
      ],
    );
    expect(find.textContaining('flutter test'), findsNothing);
    expectOne(find.textContaining('lib/login.dart'));
  });

  testWidgets('the timeline minimap has a tick per prompt, and a tick scrolls '
      'to its prompt', (tester) async {
    await show(
      tester,
      transcript: [for (var n = 1; n <= 40; n++) userMessage(n, 'Message $n')],
    );
    expectNone(find.text('Scroll to end'));
    expect(find.byTooltip('Message 40'), findsOneWidget);
    await tap(tester, find.byTooltip('Message 1'));
    expectOne(find.text('Scroll to end'));
  });

  testWidgets('scrolled up from the newest message, Scroll to end returns to '
      'it', (tester) async {
    await show(
      tester,
      transcript: [for (var n = 1; n <= 40; n++) userMessage(n, 'Message $n')],
    );
    expectNone(find.text('Scroll to end'));
    await tester.drag(
      find
          .descendant(
            of: find.byType(ChatView),
            matching: find.byType(Scrollable),
          )
          .first,
      const Offset(0, 600),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Scroll to end'));
    expectNone(find.text('Scroll to end'));
  });

  testWidgets('an assistant reply renders its Markdown: a list and a code '
      'block', (tester) async {
    await show(
      tester,
      transcript: [
        chatItem(
          item(1, BridgeItemKind.assistantMessage, ended: true),
          1,
          'Done\n- first\n- second\n```\nflutter test\n```',
        ),
      ],
    );
    expectOne(find.text('Done'));
    expectNone(find.textContaining('```'));
    expect(find.text('•'), findsNWidgets(2));
    expectOne(find.text('first'));
    expectOne(find.textContaining('flutter test'));
  });

  testWidgets('a code block names its language and copies its text', (
    tester,
  ) async {
    final copied = recordClipboard(tester);
    await show(
      tester,
      transcript: [
        chatItem(
          item(1, BridgeItemKind.assistantMessage, ended: true),
          1,
          'Run:\n```dart\nprint(1);\n```',
        ),
      ],
    );
    expectOne(find.text('dart'));
    await tap(tester, find.text('Copy'));
    expect(copied(), 'print(1);');
  });

  testWidgets('a table in a reply shows its header and rows, without pipes', (
    tester,
  ) async {
    await show(
      tester,
      transcript: [
        chatItem(
          item(1, BridgeItemKind.assistantMessage, ended: true),
          1,
          'Totals:\n| Item | Qty |\n| --- | --- |\n| Apples | 3 |',
        ),
      ],
    );
    expectOne(find.text('Item'));
    expectOne(find.text('Apples'));
    expectOne(find.text('3'));
    expectNone(find.textContaining('|'));
  });

  testWidgets('a proposed plan shows as a card with its text, and Copy copies '
      'the plan', (tester) async {
    final copied = recordClipboard(tester);
    await show(
      tester,
      transcript: [
        chatItem(
          item(1, BridgeItemKind.proposedPlan, ended: true),
          1,
          'Read the code\nWrite the test',
        ),
      ],
    );
    expectOne(find.text('Proposed plan'));
    expectOne(find.text('Write the test'));
    await tap(tester, find.text('Copy'));
    expect(copied(), 'Read the code\nWrite the test');
  });

  testWidgets('the composer footer always shows the model and permissions of '
      'the thread', (tester) async {
    await show(tester, transcript: [userMessage(1, 'Fix login')]);
    expectOne(find.byTooltip('Model'));
    expectOne(find.byTooltip('Permissions'));
  });

  testWidgets('the header reads Project › Thread, and a menu after the title '
      'renames it', (tester) async {
    await show(tester);
    final header = find.byKey(const Key('session-header'));
    expectOne(find.descendant(of: header, matching: find.text('acme-api')));
    expectOne(
      find.descendant(
        of: header,
        matching: find.byIcon(LucideIcons.chevronRight),
      ),
    );
    await tap(tester, find.byTooltip('Thread menu'));
    await tap(tester, find.text('Rename thread'));
    expectOne(find.byKey(const Key('rename field')));
  });

  testWidgets('the right panel lists Terminal, Files and Diff in T3 Code\'s '
      'order', (tester) async {
    await show(tester);
    await chord(tester, LogicalKeyboardKey.keyB, option: true);
    final labels = ['Terminal', 'Files', 'Diff'];
    final lefts = [
      for (final label in labels)
        tester.getTopLeft(find.byKey(Key('right panel tab $label'))).dx,
    ];
    expect(lefts, [...lefts]..sort());
  });

  testWidgets('the Pull request tab of the right panel shows the thread\'s '
      'pull request', (tester) async {
    await show(tester);
    project.session.gitBackend.change(
      gitStatusOf(
        pullRequest: const BridgeBranchPullRequest(
          number: 7,
          title: 'Add a feature',
          url: 'https://github.com/o/r/pull/7',
          state: 'open',
          draft: false,
          base: 'main',
        ),
      ),
    );
    await tester.pumpAndSettle();
    await chord(tester, LogicalKeyboardKey.keyB, option: true);
    await tester.ensureVisible(
      find.byKey(const Key('right panel tab Pull request')),
    );
    await tap(tester, find.byKey(const Key('right panel tab Pull request')));
    expectOne(find.byType(PullRequestTab));
    expectOne(find.text('Add a feature'));
  });

  testWidgets('the sidebar’s Pull requests opens the Pull requests page over '
      'the thread', (tester) async {
    await show(tester);
    await tap(tester, find.byKey(const Key('sidebar pull requests')));
    expectOne(find.byType(PullRequestsPage));
  });

  testWidgets(
    'the sidebar’s Workflows opens the Workflows page over the thread',
    (tester) async {
      await show(tester);
      await tap(tester, find.byKey(const Key('sidebar workflows')));
      expectOne(find.byType(WorkflowsPage));
      await tap(tester, find.byTooltip('Close'));
      expectNone(find.byType(WorkflowsPage));
    },
  );

  testWidgets('the sidebar’s Issues opens the Issues page over the thread', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, find.byKey(const Key('sidebar issues')));
    expectOne(find.byType(IssuesPage));
    await tap(tester, find.byTooltip('Close'));
    expectNone(find.byType(IssuesPage));
  });

  testWidgets('⌘U and the sidebar’s Usage open the Usage page over the thread, '
      'and its close button returns to the thread', (tester) async {
    await show(tester);
    await chord(tester, LogicalKeyboardKey.keyU);
    expectOne(find.byType(UsagePage));
    await tap(tester, find.byTooltip('Close'));
    expectNone(find.byType(UsagePage));
    await tap(tester, find.byKey(const Key('sidebar usage')));
    expectOne(find.byType(UsagePage));
  });

  testWidgets(
    '⌘⌥B opens the right panel on its Diff tab, and again closes it',
    (tester) async {
      await show(tester);
      expectNone(find.byType(DiffPanel));
      await chord(tester, LogicalKeyboardKey.keyB, option: true);
      expectOne(find.byType(DiffPanel));
      expectOne(find.byKey(const Key('right panel tab Diff')));
      await chord(tester, LogicalKeyboardKey.keyB, option: true);
      expectNone(find.byType(DiffPanel));
    },
  );

  testWidgets(
    '⇧⌘J opens the right panel on its Browser tab, which lists first, '
    'and again closes it',
    (tester) async {
      await show(tester, browser: FakeBrowserEngine.new);
      await chord(tester, LogicalKeyboardKey.keyJ, shift: true);
      expectOne(find.byType(BrowserTab));
      final lefts = [
        for (final label in ['Browser', 'Terminal'])
          tester.getTopLeft(find.byKey(Key('right panel tab $label'))).dx,
      ];
      expect(lefts, [...lefts]..sort());
      await chord(tester, LogicalKeyboardKey.keyJ, shift: true);
      expectNone(find.byType(BrowserTab));
    },
  );

  testWidgets(
    '⌘J opens the right panel on its Terminal tab and starts Terminal '
    '1, and again closes it',
    (tester) async {
      await show(tester);
      expectNone(find.byKey(const Key('right panel tab Terminal')));
      await chord(tester, LogicalKeyboardKey.keyJ);
      expectOne(find.byKey(const Key('right panel tab Terminal')));
      expectOne(find.text('Terminal 1'));
      expect(project.session.calls, contains('terminal open term-1 80x24'));
      await chord(tester, LogicalKeyboardKey.keyJ);
      expectNone(find.byKey(const Key('right panel tab Terminal')));
    },
  );

  testWidgets('Run on a project script types its command into a new terminal '
      'once the shell has printed', (tester) async {
    await show(
      tester,
      scripts: const [
        BridgeProjectScript(
          id: 'dev',
          name: 'Dev server',
          icon: 'play',
          command: 'pnpm dev',
        ),
      ],
    );
    await tap(tester, find.byKey(const Key('run dev')));
    expectOne(find.byKey(const Key('right panel tab Terminal')));
    expect(project.session.calls, contains('terminal open term-1 80x24'));
    expect(
      project.session.calls.where((c) => c.startsWith('terminal write')),
      isEmpty,
    );
    project.session.emitTerminal(
      'term-1',
      const BridgeTerminalEvent(
        kind: BridgeTerminalKind.output,
        text: '% ',
        status: '',
        hasRunningSubprocess: false,
      ),
    );
    await tester.pump();
    expect(
      project.session.calls,
      contains('terminal write term-1 ${jsonEncode(' pnpm dev\r')}'),
    );
  });

  testWidgets(
    '⌘P opens the file picker, and Enter opens the chosen file in the '
    'Files tab',
    (tester) async {
      await show(tester);
      project.session.files['README.md'] = '# Notes\n';
      project.session.gitBackend.pathList = [
        BridgePathEntry(path: 'README.md', directory: false, ignored: false),
      ];
      await chord(tester, LogicalKeyboardKey.keyP);
      expectOne(find.byKey(const Key('file picker')));
      await tester.enterText(find.byKey(const Key('file picker')), 'README');
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expectNone(find.byKey(const Key('file picker')));
      expectOne(find.byKey(const Key('right panel tab Files')));
      expectOne(find.byType(MarkdownView));
    },
  );

  testWidgets('⌘⇧F opens the project search over the thread files', (
    tester,
  ) async {
    await show(tester);
    await chord(tester, LogicalKeyboardKey.keyF, shift: true);
    expectOne(find.byKey(const Key('project search')));
  });

  testWidgets('a new thread names the agent host it runs on, and Run on lists '
      'the hosts to choose', (tester) async {
    await show(tester, transcript: [userMessage(1, 'Fix login')]);
    await chord(tester, LogicalKeyboardKey.keyN);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Run on This Mac'));
    expectOne(find.text('This Mac'));
  });

  testWidgets('Reply to this response quotes the reply in the composer', (
    tester,
  ) async {
    await show(
      tester,
      transcript: [
        chatItem(
          item(1, BridgeItemKind.assistantMessage, ended: true),
          1,
          'Use the cache',
        ),
      ],
    );
    await hover(tester, find.text('Use the cache'));
    await tap(tester, find.text('Reply to this response'));
    expect(composerText(tester), '> Use the cache\n\n');
  });

  testWidgets('⌘F finds text in the thread, Enter steps to the next match, and '
      'Escape closes the find', (tester) async {
    await show(
      tester,
      transcript: [
        userMessage(1, 'Fix login'),
        userMessage(2, 'Check the login'),
      ],
    );
    await chord(tester, LogicalKeyboardKey.keyF);
    final field = find.byKey(const Key('document find field'));
    expectOne(field);
    await tester.enterText(field, 'login');
    await tester.pumpAndSettle();
    expectOne(find.text('1 of 2'));
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expectOne(find.text('2 of 2'));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(field);
  });

  testWidgets('double-clicking the title renames the thread, and Enter saves '
      'the new name', (tester) async {
    await show(tester);
    await tester.tap(find.byKey(const Key('session title')));
    await tester.pump(const Duration(milliseconds: 50));
    await tester.tap(find.byKey(const Key('session title')));
    await tester.pumpAndSettle();
    final field = find.byKey(const Key('rename field'));
    expectOne(field);
    await tester.enterText(field, 'Login rework');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(project.calls.last, 'rename thread-1 Login rework');
    expectNone(field);
  });

  testWidgets('Rename thread in a thread’s menu opens its title for editing', (
    tester,
  ) async {
    await show(tester, threads: [threadOf('thread-2', title: 'Fix login')]);
    await tester.tap(find.text('Fix login'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Rename thread'));
    final field = find.byKey(const Key('rename field'));
    expectOne(field);
    await tester.enterText(field, 'Login fix');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(project.calls.last, endsWith(' Login fix'));
    expect(project.calls.last, startsWith('rename '));
  });

  testWidgets('a thread’s menu copies its path, branch and ID', (tester) async {
    final copied = recordClipboard(tester);
    await show(
      tester,
      threads: [
        threadOf('thread-2', title: 'Fix login', worktree: '/work/fix'),
      ],
    );
    await tester.tap(find.text('Fix login'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    expectNone(find.text('Path'));
    await tap(tester, find.text('Copy'));
    await tap(tester, find.text('Path'));
    expect(copied(), '/work/fix');

    await tester.tap(find.text('Fix login'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Copy'));
    await tap(tester, find.text('Thread ID'));
    expect(copied(), 'thread-2');
  });
}
