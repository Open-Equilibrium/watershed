import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flterm/flterm.dart' show TerminalView;
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/action_area.dart';
import 'package:liquid/src/agent/approval_card.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/chat_item.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/turn_rows.dart';
import 'package:liquid/src/agent/files_panel.dart';
import 'package:liquid/src/agent/held_list.dart';
import 'package:liquid/src/agent/composer_attachments.dart';
import 'package:liquid/src/agent/html_render_webkit.dart';
import 'package:liquid/src/agent/issues_page.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/agent/browser_tab.dart';
import 'package:liquid/src/agent/server_browser_tab.dart';
import 'package:liquid/src/agent/usage_page.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/format.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/diff/diff_panel.dart';
import 'package:liquid/src/rust/api/browser.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart' show BridgeTextStyle;
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/assistant_citation.dart';
import 'package:liquid/src/settings_page.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/rust/api/terminal.dart';
import 'package:liquid/src/theme/glass.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/document_find.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/media_block.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';

import 'fake_backend.dart';
import 'fake_browser.dart';
import 'focus_kit.dart';

const scopeQuestion = BridgeQuestion(
  id: 'scope',
  header: 'scope',
  question: 'Which scope?',
  options: ['Small', 'Large'],
  descriptions: ['', ''],
  multiSelect: false,
  custom: false,
);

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
    String root = acmeRoot,
    List<BridgeHostProject> gitProjects = const [acmeGitProject],
  }) async {
    await tester.binding.setSurfaceSize(size);
    sequence = 0;
    project = FakeAgentHost()
      ..threadList = threads
      ..gitProjectList = gitProjects;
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
    await tester.pump();
    await state.openThread('thread-1', root: root);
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
          step('Write report', BridgeStepStatus.pending),
        ],
      ),
      1,
      '',
    ),
  ];

  testWidgets('a send that fails keeps the typed prompt in the composer', (
    tester,
  ) async {
    await show(tester);
    await chord(tester, LogicalKeyboardKey.keyN);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    state.thread.model.value = null;
    await typeInComposer(tester, 'Hello agent');
    await tap(tester, find.byTooltip('Submit message'));
    expectOne(find.text('No model is available.'));
    expect(composerText(tester), 'Hello agent');
  });

  testWidgets('a start that fails after its host answered keeps the typed '
      'prompt in the composer', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1600, 900));
    project = FakeAgentHost();
    final answered = Completer<void>();
    project.gates['environmentId'] = answered;
    state = SessionState(project);
    await pumpApp(tester, AgentShell(state: state, parseDiff: parsePatch));
    state.chooseStartRoot(acmeRoot);
    await typeInComposer(tester, 'Hello agent');
    answered.complete();
    await tester.pumpAndSettle();
    project.openError = StateError('the host is busy');

    await tap(tester, find.byTooltip('Submit message'));

    expect(composerText(tester), 'Hello agent');
  });

  testWidgets('an edited queued message says Saving until the edit is saved', (
    tester,
  ) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      turns: [
        running(1),
        turnOf(2, status: BridgeTurnStatus.queued, prompt: 'Add a test'),
      ],
    );
    final saving = Completer<void>();
    project.session.gates['editQueued'] = saving;
    await tap(tester, find.byTooltip('Edit in the composer'));
    await typeInComposer(tester, 'Add a fix');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expectOne(find.text('Saving'));
    saving.complete();
    await tester.pumpAndSettle();
    expectNone(find.text('Saving'));
  });

  Future<Completer<void>> startAttaching(WidgetTester tester) async {
    await show(tester);
    await chord(tester, LogicalKeyboardKey.keyN);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    state.chooseStartRoot(acmeRoot);
    final attaching = Completer<void>();
    project.session = FakeSession(id: 'thread-3')
      ..gates['subscribe'] = attaching;
    await typeInComposer(tester, 'Hello agent');
    await tap(tester, find.byTooltip('Submit message'));
    return attaching;
  }

  testWidgets('Submit stays disabled while a new thread attaches, so a second '
      'start cannot begin, and the thread takes the next message', (
    tester,
  ) async {
    await show(tester);
    await chord(tester, LogicalKeyboardKey.keyN);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    state.chooseStartRoot(acmeRoot);
    project.session = FakeSession(id: 'thread-3');
    final subscribe = Completer<void>();
    project.session.gates['subscribe'] = subscribe;
    await typeInComposer(tester, 'Hello agent');
    await tap(tester, find.byTooltip('Submit message'));
    await typeInComposer(tester, 'Follow up');
    await tester.pumpAndSettle();

    expect(
      tester.widget<SendButton>(find.byType(SendButton)).onPressed,
      isNull,
    );
    expect(
      project.calls.where((call) => call.startsWith('start ')),
      hasLength(1),
    );

    subscribe.complete();
    await tester.pumpAndSettle();
    await typeInComposer(tester, 'Follow up');
    await tap(tester, find.byTooltip('Submit message'));
    expect(project.session.calls.where((call) => call.startsWith('send ')), [
      'send Follow up',
    ]);
  });

  testWidgets('Submit says Loading the thread… while a thread loads, Could not '
      'open the thread after it fails and Sending when ready while a new '
      'thread starts', (tester) async {
    await show(tester);
    String? reason() =>
        tester.widget<SendButton>(find.byType(SendButton)).disabledReason;
    final loading = Completer<void>();
    project.session = FakeSession(id: 'thread-2')
      ..gates['subscribe'] = loading
      ..failures['subscribe'] = StateError('the host is busy');
    unawaited(state.openThread('thread-2', root: acmeRoot));
    await tester.pump();
    expect(reason(), 'Loading the thread…');
    loading.complete();
    await tester.pumpAndSettle();
    expect(reason(), 'Could not open the thread');

    final attaching = await startAttaching(tester);
    expect(reason(), 'Sending when ready');
    attaching.complete();
    await tester.pumpAndSettle();
  });

  testWidgets('an open thread’s Submit sends while a new thread attaches', (
    tester,
  ) async {
    final attaching = await startAttaching(tester);

    project.session = FakeSession(id: 'thread-1');
    await state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();
    await typeInComposer(tester, 'Follow up');
    await tap(tester, find.byTooltip('Submit message'));
    expect(project.session.calls.where((call) => call.startsWith('send ')), [
      'send Follow up',
    ]);
    attaching.complete();
    await tester.pumpAndSettle();
  });

  testWidgets('text typed into the start composer while a new thread attaches '
      'moves into that thread’s draft', (tester) async {
    final attaching = await startAttaching(tester);
    await typeInComposer(tester, 'Follow up');

    attaching.complete();
    await tester.pumpAndSettle();
    expect(state.open.value.thread, project.startThreads.single);
    expect(composerText(tester), 'Follow up');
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
    expectOne(find.byIcon(LucideIcons.pencil));
    await tap(tester, find.byTooltip('Edit in the composer'));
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

  testWidgets('Reply to this response puts the response in the composer as a '
      'quote', (tester) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Fix login'), reply(1, 'Done.')],
      turns: [turnOf(1, prompt: 'Fix login')],
    );
    await hover(tester, find.text('Done.'));
    await tap(tester, find.byTooltip('Reply to this response'));

    expect(composerText(tester), '> Done.\n\n');
  });

  testWidgets('a turn outside Git shows its changes without Open diff', (
    tester,
  ) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Fix login'), reply(1, 'Done')],
      turns: [turnOf(1, prompt: 'Fix login', files: 2, added: 5, removed: 1)],
    );
    project.session.gitBackend.change(gitStatusOf(repository: false));
    await tester.pumpAndSettle();
    expectOne(find.text('2 changed files'));
    expectNone(find.text('Open diff'));
  });

  testWidgets('a turn ends with its changes and Open diff; Fork from this '
      'response opens the fork at once under the id Liquid gives it', (
    tester,
  ) async {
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
    final forking = Completer<void>();
    project.session.gates['fork'] = forking;
    await tester.tap(find.byTooltip('Fork from this response'));
    await tester.pump();
    final id = project.session.forks.single;
    expect(id, matches(RegExp(r'^thread-[0-9a-f]{24}$')));
    expect(state.open.value.thread, id);
    forking.complete();
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 10)),
    );
    await tester.pumpAndSettle();
    expect(actions(), ['fork 1']);
    expect(project.calls, contains('open $id'));
  });

  testWidgets('a command that Stop cancels stops spinning and reads Stopped, '
      'live and after the thread is reopened', (tester) async {
    final command = item(
      3,
      BridgeItemKind.commandExecution,
      tool: 'bash',
      target: 'npm test',
    );
    await show(
      tester,
      transcript: [userMessage(1, 'Run the tests')],
      turns: [running(1)],
    );
    await emit(
      tester,
      (seq) => event(BridgeEventKind.itemStarted, seq, turn: 1, item: command),
    );
    expect(find.byIcon(LucideIcons.loader), findsOneWidget);
    await emit(
      tester,
      (seq) => event(
        BridgeEventKind.itemCompleted,
        seq,
        turn: 1,
        item: item(
          3,
          BridgeItemKind.commandExecution,
          tool: 'bash',
          target: 'npm test',
          ended: true,
          stopped: true,
        ),
      ),
    );
    expectOne(find.textContaining('Stopped'));
    expect(find.byIcon(LucideIcons.loader), findsNothing);

    await show(
      tester,
      transcript: [
        userMessage(1, 'Run the tests'),
        chatItem(
          item(
            3,
            BridgeItemKind.commandExecution,
            tool: 'bash',
            target: 'npm test',
            ended: true,
            stopped: true,
          ),
          1,
          '',
        ),
      ],
    );
    expectOne(find.textContaining('Stopped'));
    expect(find.byIcon(LucideIcons.loader), findsNothing);
  });

  testWidgets('an approval waits above the composer, not among the replies, '
      'and the reply order stays', (tester) async {
    await show(
      tester,
      transcript: [
        userMessage(1, 'Run the build'),
        chatItem(
          item(21, BridgeItemKind.assistantMessage, ended: true),
          1,
          'Before',
        ),
        chatItem(
          item(22, BridgeItemKind.approvalRequest, requestId: 'a1'),
          1,
          '',
        ),
        chatItem(
          item(23, BridgeItemKind.assistantMessage, ended: true),
          1,
          'After',
        ),
      ],
      turns: [running(1)],
      requests: [approvalOf('a1')],
    );
    expectOne(find.byType(ApprovalRow));
    expect(
      tester.getBottomLeft(find.byType(ApprovalRow)).dy,
      lessThanOrEqualTo(
        tester.getTopLeft(find.byKey(const Key('composer'))).dy,
      ),
    );
    expect(
      tester.getTopLeft(find.text('After')).dy,
      lessThan(tester.getTopLeft(find.byType(ApprovalRow)).dy),
    );
  });

  testWidgets('one pending approval shows above the composer, the oldest '
      'first, and the next appears once it is answered', (tester) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      turns: [running(1)],
      requests: [
        approvalOf('a1', prompt: 'rm one'),
        approvalOf('a2', prompt: 'rm two'),
      ],
    );
    expectOne(find.byType(ApprovalRow));
    expectOne(find.text('rm one'));
    expectNone(find.text('rm two'));
    await tap(tester, find.text('Approve'));
    expect(actions(), ['respond a1 accept']);
    await emit(
      tester,
      (seq) => event(BridgeEventKind.requestResolved, seq, requestId: 'a1'),
    );
    expectNone(find.text('rm one'));
    expectOne(find.text('rm two'));
  });

  testWidgets('a steer reads Steer · waiting to be read until the agent reads '
      'it, then Steer', (tester) async {
    await show(
      tester,
      transcript: [
        chatItem(
          item(
            11,
            BridgeItemKind.userMessage,
            ended: true,
            steer: const BridgeSteer(waiting: true, promoted: false),
          ),
          1,
          'You okay?',
        ),
      ],
    );
    expectOne(find.text('Steer · waiting to be read'));
    await emit(
      tester,
      (seq) => event(
        BridgeEventKind.itemUpdated,
        seq,
        turn: 1,
        item: item(
          11,
          BridgeItemKind.userMessage,
          ended: true,
          steer: const BridgeSteer(waiting: false, promoted: false),
        ),
      ),
    );
    expectOne(find.text('Steer'));
    expectNone(find.text('Steer · waiting to be read'));
  });

  testWidgets('a run of steers shows one Steer marker, on its first message', (
    tester,
  ) async {
    await show(
      tester,
      transcript: [
        chatItem(
          item(10, BridgeItemKind.userMessage, ended: true),
          1,
          'Run it',
        ),
        chatItem(
          item(
            11,
            BridgeItemKind.userMessage,
            ended: true,
            steer: const BridgeSteer(waiting: false, promoted: false),
          ),
          1,
          'You okay?',
        ),
        chatItem(
          item(
            12,
            BridgeItemKind.userMessage,
            ended: true,
            steer: const BridgeSteer(waiting: false, promoted: false),
          ),
          1,
          'Hello?',
        ),
      ],
    );
    expectOne(find.text('Steer'));
  });

  testWidgets('Hide successful keeps a stopped tool call visible and hides a '
      'successful one', (tester) async {
    await show(
      tester,
      chat: ChatSettingsController(
        const ChatSettings(toolCalls: ToolCallVisibility.hideSuccessful),
      ),
      transcript: [
        userMessage(1, 'Run the checks'),
        chatItem(
          item(
            11,
            BridgeItemKind.commandExecution,
            tool: 'bash',
            target: 'npm test',
            ended: true,
            stopped: true,
          ),
          1,
          '',
        ),
        chatItem(
          item(
            12,
            BridgeItemKind.commandExecution,
            tool: 'bash',
            target: 'npm run lint',
            ended: true,
          ),
          1,
          '',
        ),
      ],
    );
    expectOne(find.textContaining('npm test'));
    expect(find.textContaining('npm run lint'), findsNothing);
  });

  testWidgets('a system notice keeps its warning text in every tool-call '
      'visibility mode', (tester) async {
    for (final mode in ToolCallVisibility.values) {
      await show(
        tester,
        chat: ChatSettingsController(ChatSettings(toolCalls: mode)),
        transcript: [
          userMessage(1, 'Run it'),
          chatItem(
            item(11, BridgeItemKind.dynamicToolCall, tool: 'bash', ended: true),
            1,
            '',
          ),
          chatItem(
            item(31, BridgeItemKind.systemNotice, ended: true, warning: true),
            1,
            'Rate limit reached',
          ),
        ],
        turns: [turnOf(1, prompt: 'Run it')],
      );
      expectOne(find.text('Rate limit reached'));
      expect(
        tester.widget<WarningNotice>(find.byType(WarningNotice)).info,
        isFalse,
      );
    }
  });

  testWidgets('a message sent while several approvals wait declines each of '
      'them, then steers the turn', (tester) async {
    await show(
      tester,
      transcript: [
        userMessage(1, 'Run the build'),
        chatItem(
          item(12, BridgeItemKind.approvalRequest, requestId: 'a1'),
          1,
          '',
        ),
        chatItem(
          item(13, BridgeItemKind.approvalRequest, requestId: 'a2'),
          1,
          '',
        ),
      ],
      turns: [running(1)],
      requests: [approvalOf('a1'), approvalOf('a2')],
    );
    await typeInComposer(tester, 'Use the other flag');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(actions(), [
      'respond a1 decline',
      'respond a2 decline',
      'steer Use the other flag',
    ]);
  });

  testWidgets('a message sent while approvals wait is cancelled when another '
      'thread is opened before the declines finish, and its draft stays', (
    tester,
  ) async {
    await show(
      tester,
      transcript: [
        userMessage(1, 'Run the build'),
        chatItem(
          item(12, BridgeItemKind.approvalRequest, requestId: 'a1'),
          1,
          '',
        ),
        chatItem(
          item(13, BridgeItemKind.approvalRequest, requestId: 'a2'),
          1,
          '',
        ),
      ],
      turns: [running(1)],
      requests: [approvalOf('a1'), approvalOf('a2')],
    );
    final origin = project.session..failsAfterClose = true;
    final declined = Completer<void>();
    origin.gates['respond a1'] = declined;
    await typeInComposer(tester, 'Use the other flag');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();

    final other = FakeSession(id: 'thread-2');
    project.session = other;
    await state.openThread('thread-2', root: acmeRoot);
    await tester.pumpAndSettle();
    declined.complete();
    await tester.pumpAndSettle();

    expect(origin.calls.where((call) => !call.startsWith('changes')), [
      'respond a1 decline',
    ]);
    expect(other.calls.where((call) => !call.startsWith('changes')), isEmpty);
    expect(composerText(tester), isEmpty);

    project.session = FakeSession(id: 'thread-1');
    await state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();
    expect(composerText(tester), 'Use the other flag');
  });

  testWidgets(
    'a message sent while approvals wait keeps its files with its '
    'draft when the thread opened before the declines finish asks a question',
    (tester) async {
      final pickFiles = MediaPlatform.pickFiles;
      MediaPlatform.pickFiles = () async => [
        MediaSource.bytes('notes.txt', Uint8List(3)),
      ];
      addTearDown(() => MediaPlatform.pickFiles = pickFiles);
      await show(
        tester,
        transcript: [
          userMessage(1, 'Run the build'),
          chatItem(
            item(12, BridgeItemKind.approvalRequest, requestId: 'a1'),
            1,
            '',
          ),
        ],
        turns: [running(1)],
        requests: [approvalOf('a1')],
      );
      final origin = project.session..failsAfterClose = true;
      final declined = Completer<void>();
      origin.gates['respond a1'] = declined;
      await tap(tester, find.byTooltip('Attach files'));
      await typeInComposer(tester, 'Use the other flag');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();

      project.session = FakeSession(id: 'thread-2')
        ..current = snapshotOf(
          requests: [
            questionsOf('q1', const [scopeQuestion]),
          ],
        );
      await state.openThread('thread-2', root: acmeRoot);
      await tester.pumpAndSettle();
      expectOne(find.text('Which scope?'));

      declined.complete();
      await tester.pumpAndSettle();
      project.session = FakeSession(id: 'thread-1');
      await state.openThread('thread-1', root: acmeRoot);
      await tester.pumpAndSettle();
      expect(composerText(tester), 'Use the other flag');
      expectOne(find.text('notes.txt'));
    },
  );

  testWidgets('a message sent while several approvals wait stops at a decline '
      'that fails: nothing is sent and the draft stays', (tester) async {
    await show(
      tester,
      transcript: [
        userMessage(1, 'Run the build'),
        chatItem(
          item(12, BridgeItemKind.approvalRequest, requestId: 'a1'),
          1,
          '',
        ),
        chatItem(
          item(13, BridgeItemKind.approvalRequest, requestId: 'a2'),
          1,
          '',
        ),
      ],
      turns: [running(1)],
      requests: [approvalOf('a1'), approvalOf('a2')],
    );
    project.session.failures['respond a1'] = StateError('host refused');
    await typeInComposer(tester, 'Use the other flag');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(actions(), ['respond a1 decline']);
    expect(composerText(tester), 'Use the other flag');
    expectOne(find.textContaining('Could not answer'));
  });

  testWidgets('in a short window the Submit button stays on screen with a long '
      'draft and an attachment', (tester) async {
    final pickFiles = MediaPlatform.pickFiles;
    MediaPlatform.pickFiles = () async => [
      MediaSource.bytes('notes.txt', Uint8List(3)),
    ];
    addTearDown(() => MediaPlatform.pickFiles = pickFiles);
    await show(
      tester,
      transcript: [userMessage(1, 'Why slow?')],
      size: const Size(900, 240),
    );
    await typeInComposer(
      tester,
      List.generate(30, (line) => 'line $line').join('\n'),
    );
    await tap(tester, find.byTooltip('Attach files'));
    expectOne(find.text('notes.txt'));
    expect(
      tester.getBottomLeft(find.byTooltip('Submit message')).dy,
      lessThanOrEqualTo(420),
    );
  });

  testWidgets('while an approval waits, the primary button steers even when '
      'Queue is the follow-up', (tester) async {
    await show(
      tester,
      chat: ChatSettingsController(
        const ChatSettings(followUp: FollowUp.queue),
      ),
      transcript: [
        userMessage(1, 'Run the build'),
        chatItem(
          item(12, BridgeItemKind.approvalRequest, requestId: 'a1'),
          1,
          '',
        ),
      ],
      turns: [running(1)],
      requests: [approvalOf('a1')],
    );
    await typeInComposer(tester, 'Use the other flag');
    expectOne(find.bySemanticsLabel('Steer message'));
    expectNone(find.bySemanticsLabel('Queue message'));
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(actions(), ['respond a1 decline', 'steer Use the other flag']);
  });

  testWidgets('while an approval waits, Command-Enter declines it and queues '
      'the message behind the turn', (tester) async {
    await show(
      tester,
      transcript: [
        userMessage(1, 'Run the build'),
        chatItem(
          item(12, BridgeItemKind.approvalRequest, requestId: 'a1'),
          1,
          '',
        ),
      ],
      turns: [running(1)],
      requests: [approvalOf('a1')],
    );
    await typeInComposer(tester, 'Use the other flag');
    await chord(tester, LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(actions(), ['respond a1 decline', 'send Use the other flag']);
  });

  testWidgets('a running turn shows Working for its time at the end of the '
      'chat until the turn ends', (tester) async {
    final started = DateTime.now().millisecondsSinceEpoch - 90000;
    await show(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      turns: [turnOf(1, status: BridgeTurnStatus.running, startedMs: started)],
    );
    expectOne(find.text('Working for 1m 30s'));
    project.session.turnList = [turnOf(1, prompt: 'Run the build')];
    await emit(
      tester,
      (seq) => event(BridgeEventKind.turnCompleted, seq, turn: 1),
    );
    expectNone(find.textContaining('Working for'));
  });

  testWidgets('a running turn waiting on an approval or a question says so '
      'instead of Working for its time', (tester) async {
    final started = DateTime.now().millisecondsSinceEpoch - 90000;
    for (final (request, label) in [
      (approvalOf('a1'), 'Waiting for approval'),
      (questionsOf('q1', const [scopeQuestion]), 'Waiting for input'),
    ]) {
      await show(
        tester,
        transcript: [userMessage(1, 'Run the build')],
        turns: [
          turnOf(1, status: BridgeTurnStatus.running, startedMs: started),
        ],
        requests: [request],
      );
      expectOne(
        find.descendant(
          of: find.byType(WorkingRow),
          matching: find.text(label),
        ),
      );
      expectNone(find.textContaining('Working for'));
    }
  });

  testWidgets('reasoning sits in its tool group with a brain and its first '
      'line, and empty reasoning is hidden', (tester) async {
    await show(
      tester,
      transcript: [
        userMessage(1, 'Fix it'),
        chatItem(
          item(41, BridgeItemKind.reasoning, ended: true),
          1,
          'Plan the\nchange',
        ),
        chatItem(item(42, BridgeItemKind.reasoning, ended: true), 1, '  '),
        chatItem(
          item(
            43,
            BridgeItemKind.commandExecution,
            tool: 'bash',
            target: 'npm test',
            ended: true,
          ),
          1,
          '',
        ),
      ],
    );
    expectOne(find.byKey(const Key('tool group')));
    expectOne(find.byIcon(LucideIcons.brain));
    expectOne(find.text('Plan the change'));
  });

  BridgeTranscriptItem command(int id, int turn, String line, String out) =>
      chatItem(
        item(
          id,
          BridgeItemKind.commandExecution,
          tool: 'bash',
          target: line,
          ended: true,
        ),
        turn,
        out,
      );

  testWidgets('a finished turn folds its work into "Worked for" its time, and '
      'the fold opens to the work; a stopped turn says so', (tester) async {
    const started = 1000000;
    for (final (status, label) in [
      (BridgeTurnStatus.completed, 'Worked for 12s'),
      (BridgeTurnStatus.aborted, 'You stopped after 12s'),
    ]) {
      await show(
        tester,
        transcript: [
          userMessage(1, 'Fix it'),
          command(43, 1, 'npm test', ''),
          command(44, 1, 'npm run lint', ''),
          reply(1, 'Done'),
        ],
        turns: [
          turnOf(
            1,
            status: status,
            startedMs: started,
            endedMs: started + 12000,
          ),
        ],
      );
      expectOne(find.text('Done'));
      expectNone(find.byKey(const Key('tool group')));
      await tap(tester, find.text(label));
      expectOne(find.byKey(const Key('tool group')));
    }
  });

  testWidgets('a tool row opens to its command and its output', (tester) async {
    await show(
      tester,
      transcript: [
        userMessage(1, 'Fix it'),
        command(43, 1, 'npm test', 'All 12 passed'),
        command(44, 1, 'npm run lint', ''),
      ],
    );
    await tap(tester, find.byKey(const Key('tool group')));
    expectNone(find.text('All 12 passed'));
    await tap(
      tester,
      find.textContaining('npm test', findRichText: true).first,
    );
    expectOne(find.text('All 12 passed'));
    expectOne(find.text('\$ npm test'));
  });

  testWidgets('an opened tool group scrolls within T3\'s 18 rem area', (
    tester,
  ) async {
    await show(
      tester,
      transcript: [
        userMessage(1, 'Fix it'),
        for (var n = 0; n < 30; n++) command(50 + n, 1, 'step $n', ''),
      ],
    );
    await tap(tester, find.byKey(const Key('tool group')));
    final area = find.bySemanticsLabel('Tool calls');
    expectOne(area);
    expect(tester.getSize(area).height, lessThanOrEqualTo(288));
  });

  testWidgets('reasoning reads as Markdown: a bold summary shows without '
      'asterisks, and opening it shows the whole thought', (tester) async {
    ChatMarkdown.read = (text) => [
      for (final paragraph in text.split('\n\n'))
        BridgePasted(
          kind: BridgePastedKind.paragraph,
          paragraph: BridgeParagraph(
            id: '',
            style: BridgeTextStyle.paragraph,
            indent: 0,
            runs: [
              for (final (index, part) in paragraph.split('**').indexed)
                if (part.isNotEmpty)
                  BridgeRun(
                    text: part,
                    marks: [
                      if (index.isOdd)
                        const BridgeMark(kind: BridgeMarkKind.bold),
                    ],
                  ),
            ],
          ),
          language: '',
          text: '',
        ),
    ];
    await show(
      tester,
      transcript: [
        userMessage(1, 'Chart it'),
        chatItem(
          item(41, BridgeItemKind.reasoning, ended: true),
          1,
          '**Designing native chart UI**\n\nCompare the bars first.',
        ),
        chatItem(
          item(
            42,
            BridgeItemKind.commandExecution,
            tool: 'bash',
            target: 'npm test',
            ended: true,
          ),
          1,
          '',
        ),
      ],
    );
    final chat = find.byType(ChatView);
    expectNone(find.descendant(of: chat, matching: find.textContaining('**')));
    final summary = find.descendant(
      of: chat,
      matching: find.text('Designing native chart UI Compare the bars first.'),
    );
    expectOne(summary);

    await tap(tester, find.byKey(const Key('tool group')));
    await tap(tester, find.byIcon(LucideIcons.brain));
    expectOne(
      find.descendant(
        of: find.descendant(of: chat, matching: find.byType(MarkdownView)),
        matching: find.text('Compare the bars first.', findRichText: true),
      ),
    );
    expectNone(find.descendant(of: chat, matching: find.textContaining('**')));
  });

  testWidgets('the final reply of a finished turn offers Copy, Fork and Reply '
      'as icons with tooltips, and its time; the actions show on hover unless '
      'tool calls follow the reply', (tester) async {
    final ended = DateTime(2026, 12, 15, 9, 41).millisecondsSinceEpoch;
    await show(
      tester,
      transcript: [userMessage(1, 'Fix login'), reply(1, 'Done')],
      turns: [turnOf(1, prompt: 'Fix login', endedMs: ended)],
    );
    for (final tip in [
      'Copy message',
      'Reply to this response',
      'Fork from this response',
    ]) {
      expectOne(find.byTooltip(tip));
    }
    final replyRow = find
        .ancestor(
          of: find.byTooltip('Copy message'),
          matching: find.byType(Opacity),
        )
        .first;
    expectNone(
      find.descendant(of: replyRow, matching: find.text('Copy message')),
    );
    expectOne(find.text(formatClockMs(ended)));
    double opacity() => tester.widget<Opacity>(replyRow).opacity;
    expect(opacity(), 0);

    await show(
      tester,
      transcript: [
        userMessage(1, 'Fix login'),
        reply(1, 'Done'),
        chatItem(
          item(
            13,
            BridgeItemKind.commandExecution,
            tool: 'bash',
            target: 'npm test',
            ended: true,
          ),
          1,
          '',
        ),
      ],
      turns: [turnOf(1, prompt: 'Fix login', endedMs: ended)],
    );
    expect(opacity(), 1);

    await show(
      tester,
      transcript: [userMessage(1, 'Fix login'), reply(1, 'Done')],
      turns: [turnOf(1, status: BridgeTurnStatus.running, prompt: 'Fix login')],
    );
    expectNone(find.byTooltip('Copy message'));
  });

  testWidgets('a minimap marks each prompt on the left, 8 px apart, from two '
      'prompts on, hidden until the pointer reaches it', (tester) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Fix login'), reply(1, 'Done')],
      turns: [turnOf(1, prompt: 'Fix login')],
    );
    expectNone(find.byKey(const Key('minimap mark')));

    await show(
      tester,
      transcript: [
        userMessage(1, 'Fix login'),
        reply(1, 'Done'),
        userMessage(2, 'Now the tests'),
        reply(2, 'Passing'),
      ],
      turns: [
        turnOf(1, prompt: 'Fix login'),
        turnOf(2, prompt: 'Now the tests'),
      ],
    );
    final marks = find.byKey(const Key('minimap mark'));
    expect(marks, findsNWidgets(2));
    final chat = tester.getRect(find.byType(ChatView));
    expect(
      tester.getCenter(marks.first).dx - chat.left,
      lessThan(chat.width / 2),
    );
    expect(
      tester.getTopLeft(marks.at(1)).dy - tester.getBottomLeft(marks.at(0)).dy,
      8,
    );
    double opacity() => tester
        .widget<Opacity>(
          find.ancestor(of: marks.first, matching: find.byType(Opacity)).first,
        )
        .opacity;
    expect(opacity(), 0);
    await hover(tester, marks.first);
    expect(opacity(), 1);
  });

  testWidgets('a minimap with more prompts than its height holds shows fewer '
      'marks, and a mark that covers several lists them, so the newest prompt '
      'is reachable', (tester) async {
    await show(
      tester,
      size: const Size(1600, 400),
      transcript: [
        for (var turn = 1; turn <= 40; turn++) ...[
          userMessage(turn, 'Prompt $turn'),
          reply(turn, 'Done $turn'),
        ],
      ],
      turns: [
        for (var turn = 1; turn <= 40; turn++)
          turnOf(turn, prompt: 'Prompt $turn'),
      ],
    );
    expect(
      find.byKey(const Key('minimap mark')).evaluate().length,
      lessThan(40),
    );
    final last = find.byKey(const Key('minimap mark')).last;
    await hover(tester, last);
    await tester.tap(last);
    await tester.pumpAndSettle();
    expectOne(find.byType(Menu));
    final newest = find.descendant(
      of: find.byType(Menu),
      matching: find.text('Prompt 40'),
    );
    expectOne(newest);
    await tester.tap(newest);
    await tester.pumpAndSettle();
    expectNone(find.byType(Menu));
  });

  testWidgets('an approval shows once its request opens, even before its '
      'transcript item names the request', (tester) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      turns: [running(1)],
    );
    await emit(
      tester,
      (seq) => event(
        BridgeEventKind.itemStarted,
        seq,
        turn: 1,
        item: item(12, BridgeItemKind.approvalRequest),
      ),
    );
    await emit(
      tester,
      (seq) =>
          event(BridgeEventKind.requestOpened, seq, request: approvalOf('a1')),
    );
    expectOne(find.text('Command approval'));
    await emit(
      tester,
      (seq) => event(
        BridgeEventKind.itemUpdated,
        seq,
        turn: 1,
        item: item(12, BridgeItemKind.approvalRequest, requestId: 'a1'),
      ),
    );
    expectOne(find.text('Command approval'));
  });

  testWidgets('a new approval leaves Settings open', (tester) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      turns: [running(1)],
    );
    await chord(tester, LogicalKeyboardKey.comma);
    expectOne(find.byType(SettingsDialog));
    await emit(
      tester,
      (seq) =>
          event(BridgeEventKind.requestOpened, seq, request: approvalOf('a1')),
    );
    expectOne(find.byType(SettingsDialog));
  });

  testWidgets('a new approval leaves a page pushed over the chat open', (
    tester,
  ) async {
    await show(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      turns: [running(1)],
    );
    Navigator.of(
      tester.element(find.byType(AgentShell)),
    ).push(MaterialPageRoute<void>(builder: (_) => const Text('Pushed page')));
    await tester.pumpAndSettle();
    await emit(
      tester,
      (seq) =>
          event(BridgeEventKind.requestOpened, seq, request: approvalOf('a1')),
    );
    expectOne(find.text('Pushed page'));
  });

  testWidgets('an approval names its kind and warning, Approve answers it, '
      'and More offers the options no button shows', (tester) async {
    await show(
      tester,
      transcript: [
        userMessage(1, 'Run the build'),
        chatItem(
          item(12, BridgeItemKind.approvalRequest, requestId: 'a1'),
          1,
          '',
        ),
      ],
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
      transcript: [
        userMessage(1, 'Run the build'),
        chatItem(
          item(12, BridgeItemKind.approvalRequest, requestId: 'a1'),
          1,
          '',
        ),
      ],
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

  testWidgets('a typed answer stays with its question when Previous and Next '
      'return to it', (tester) async {
    await show(
      tester,
      requests: [
        questionsOf('q1', [
          questionOf('scope', 'Which scope?'),
          questionOf('style', 'Which styles?'),
        ]),
      ],
    );
    await read(tester);
    await tester.enterText(find.byKey(const Key('answer')), 'Whole repo');
    await tester.pump();
    await tap(tester, find.text('Next question'));
    expectOne(find.text('Which styles?'));
    await tester.enterText(find.byKey(const Key('answer')), 'Docs only');
    await tap(tester, find.text('Previous'));
    expectOne(find.text('Whole repo'));
    await tap(tester, find.text('Next question'));
    expectOne(find.text('Docs only'));
  });

  testWidgets('a task list opens into its steps with their status', (
    tester,
  ) async {
    await show(
      tester,
      transcript: researching(),
      turns: [turnOf(1, status: BridgeTurnStatus.running)],
    );
    expectOne(find.text('Tasks 1/3 · Explore'));
    expectNone(find.text('Plan research'));

    await tap(tester, find.text('Tasks 1/3 · Explore'));
    expectOne(find.text('Plan research'));
    expectOne(find.text('Write report'));
    expectOne(find.text('Completed'));
    expectOne(find.text('Running'));
    expectOne(find.text('Pending'));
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

  testWidgets('Scroll to end, shown once scrolled up a little, covers none of '
      'the newest rows, even above a tall composer', (tester) async {
    await show(
      tester,
      transcript: [
        for (var n = 1; n <= 30; n++) userMessage(n, 'Message $n'),
        for (var n = 0; n < 3; n++)
          chatItem(
            item(
              90 + n,
              BridgeItemKind.commandExecution,
              tool: 'bash',
              target: 'npm test $n',
              ended: true,
            ),
            30,
            '',
          ),
      ],
    );
    await typeInComposer(tester, List.filled(12, 'line').join('\n'));
    final list = find
        .descendant(
          of: find.byType(ChatView),
          matching: find.byType(Scrollable),
        )
        .first;
    tester.binding.handlePointerEvent(
      PointerScrollEvent(
        position: tester.getCenter(list),
        scrollDelta: const Offset(0, -12),
      ),
    );
    await tester.pumpAndSettle();
    final button = find.byKey(const Key('scroll to end'));
    expectOne(button);
    final tools = find.byKey(const Key('tool group'));
    expect(tester.getRect(button).overlaps(tester.getRect(tools)), isFalse);
  });

  Future<void> scrollUp(WidgetTester tester) async {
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
  }

  group('while a turn runs', () {
    final streamed = item(900, BridgeItemKind.assistantMessage);

    Future<void> showRunning(WidgetTester tester) => show(
      tester,
      transcript: [
        for (var n = 1; n <= 40; n++) userMessage(n, 'Message $n'),
        chatItem(streamed, 40, 'Working on it.'),
      ],
      turns: [turnOf(40, status: BridgeTurnStatus.running)],
    );

    Future<void> wheel(WidgetTester tester, double by) async {
      tester.binding.handlePointerEvent(
        PointerScrollEvent(
          position: tester.getCenter(find.byType(ChatView)),
          scrollDelta: Offset(0, by),
        ),
      );
      await tester.pumpAndSettle();
    }

    Future<void> streamMore(WidgetTester tester) => emit(
      tester,
      (at) => event(
        BridgeEventKind.contentDelta,
        at,
        item: streamed,
        text: '\n\nMore\n\ntext\n\nfollows.',
      ),
    );

    Future<void> addRow(WidgetTester tester, int id) => emit(
      tester,
      (at) => event(
        BridgeEventKind.itemStarted,
        at,
        turn: 40,
        item: item(id, BridgeItemKind.assistantMessage),
        text: '',
      ),
    );

    Future<void> setTurn(WidgetTester tester, BridgeTurnStatus status) {
      project.session.turnList = [turnOf(40, status: status)];
      return emit(tester, (at) => event(BridgeEventKind.turnsChanged, at));
    }

    for (final (distance, wheeled) in [
      ('a little', -200.0),
      ('far', -1200.0),
    ]) {
      testWidgets('the row being read stays where it is, scrolled up '
          '$distance', (tester) async {
        await showRunning(tester);
        await wheel(tester, wheeled);
        final read = find.text(wheeled == -200 ? 'Message 36' : 'Message 24');
        final top = tester.getTopLeft(read).dy;
        void expectHeld(String after) => expect(
          tester.getTopLeft(read).dy,
          moreOrLessEquals(top, epsilon: 0.5),
          reason: after,
        );

        await streamMore(tester);
        expectHeld('a reply grew');
        await addRow(tester, 901);
        expectHeld('a row arrived');
        await setTurn(tester, BridgeTurnStatus.aborted);
        expectHeld('the working row went away');
        await setTurn(tester, BridgeTurnStatus.running);
        expectHeld('the working row appeared');
        await wheel(tester, -40);
        expect(
          tester.getTopLeft(read).dy,
          moreOrLessEquals(top + 40, epsilon: 0.5),
        );

        await tester.tap(find.text('Scroll to end'));
        await tester.pumpAndSettle();
        expectNone(find.text('Scroll to end'));
        expectOne(find.byType(WorkingRow));
      });
    }

    testWidgets('scrolling back over a reply that grew unseen moves the rows '
        'by what the wheel turns', (tester) async {
      await showRunning(tester);
      await wheel(tester, -1200);
      for (var times = 0; times < 6; times++) {
        await streamMore(tester);
      }
      for (var turned = 0; turned < 11; turned++) {
        final row = [
          for (var n = 40; n > 0; n--)
            if (find.text('Message $n').hitTestable() case final found
                when found.evaluate().isNotEmpty &&
                    tester.getTopLeft(found).dy > 200)
              found,
        ].last;
        final top = tester.getTopLeft(row).dy;
        await wheel(tester, 100);
        expect(
          tester.getTopLeft(row).dy,
          moreOrLessEquals(top - 100, epsilon: 0.5),
        );
      }
    });

    testWidgets('a reply taller than the view keeps the line being read '
        'where it is as text follows it', (tester) async {
      await showRunning(tester);
      await emit(
        tester,
        (at) => event(
          BridgeEventKind.contentDelta,
          at,
          item: streamed,
          text: [for (var n = 0; n < 80; n++) '\n\nLine $n.'].join(),
        ),
      );
      await wheel(tester, -400);
      final read = find.text('Line 60.', findRichText: true);
      final top = tester.getTopLeft(read).dy;
      await streamMore(tester);
      expect(tester.getTopLeft(read).dy, moreOrLessEquals(top, epsilon: 0.5));
    });

    testWidgets('queueing a message leaves the row being read where it is, '
        'and sending one returns to the end', (tester) async {
      await showRunning(tester);
      await wheel(tester, -200);
      final read = find.text('Message 36');
      final top = tester.getTopLeft(read).dy;
      await tester.enterText(find.byKey(const Key('composer')), 'Later');
      await chord(tester, LogicalKeyboardKey.enter);
      expect(tester.getTopLeft(read).dy, moreOrLessEquals(top, epsilon: 0.5));

      await tester.enterText(find.byKey(const Key('composer')), 'Go on');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expectNone(find.text('Scroll to end'));
      expect(actions().where((call) => call.contains('Later')), hasLength(1));
      expect(actions().where((call) => call.contains('Go on')), hasLength(1));
    });

    testWidgets('a jump to a prompt, from the minimap or from find, shows it '
        'and holds it while text arrives', (tester) async {
      await showRunning(tester);
      Future<void> expectHeld(String prompt) async {
        final shown = find.descendant(
          of: find.byType(HeldList),
          matching: find.text(prompt),
        );
        final top = tester.getTopLeft(shown).dy;
        expect(
          tester.getRect(find.byType(ChatView)).contains(Offset(800, top)),
          isTrue,
        );
        await streamMore(tester);
        await addRow(tester, 901);
        expect(
          tester.getTopLeft(shown).dy,
          moreOrLessEquals(top, epsilon: 0.5),
        );
      }

      await tester.tap(find.byKey(const Key('minimap mark')).at(4));
      await tester.pumpAndSettle();
      await expectHeld('Message 5');

      await chord(tester, LogicalKeyboardKey.keyF);
      await tester.enterText(
        find.descendant(
          of: find.byType(DocumentFind),
          matching: find.byType(TextField),
        ),
        'Message 20',
      );
      await tester.pumpAndSettle();
      await expectHeld('Message 20');
    });

    testWidgets('at the end the view follows the newest text', (tester) async {
      await showRunning(tester);
      final bottom = tester.getBottomLeft(find.byType(WorkingRow)).dy;
      await streamMore(tester);
      await addRow(tester, 901);
      expect(
        tester.getBottomLeft(find.byType(WorkingRow)).dy,
        moreOrLessEquals(bottom, epsilon: 0.5),
      );
      expectNone(find.text('Scroll to end'));
    });

    testWidgets('a view brought back to the end by a reply getting shorter '
        'rests there and offers no Scroll to end', (tester) async {
      await showRunning(tester);
      await streamMore(tester);
      final working = find.byType(WorkingRow);
      final bottom = tester.getBottomLeft(working).dy;
      await wheel(tester, -10);
      expectOne(find.text('Scroll to end'));
      project.session.emit(
        event(
          BridgeEventKind.itemCompleted,
          ++sequence,
          item: streamed,
          text: 'Done.',
        ),
      );
      await tester.pump();
      await tester.pump();
      expect(
        tester.getBottomLeft(working).dy,
        moreOrLessEquals(bottom, epsilon: 0.5),
      );
      await tester.pumpAndSettle();
      expectNone(find.text('Scroll to end'));
    });
  });

  testWidgets('Scroll to end floats 4 points above the composer, whatever '
      'its height', (tester) async {
    await show(
      tester,
      transcript: [for (var n = 1; n <= 40; n++) userMessage(n, 'Message $n')],
    );
    await scrollUp(tester);
    final button = find.byKey(const Key('scroll to end'));
    final composer = find.byType(InputCard);
    expect(
      tester.getRect(composer).top - tester.getRect(button).bottom,
      moreOrLessEquals(4),
    );

    await typeInComposer(tester, List.filled(12, 'line').join('\n'));
    expect(
      tester.getRect(composer).top - tester.getRect(button).bottom,
      moreOrLessEquals(4),
    );
  });

  testWidgets('Scroll to end adds what the thread waits on as T3\'s '
      'secondary text', (tester) async {
    await show(
      tester,
      transcript: [for (var n = 1; n <= 40; n++) userMessage(n, 'Message $n')],
      turns: [
        turnOf(
          40,
          status: BridgeTurnStatus.running,
          startedMs: DateTime.now().millisecondsSinceEpoch,
        ),
      ],
      requests: [approvalOf('a1')],
    );
    await scrollUp(tester);
    expectOne(
      find.descendant(
        of: find.byKey(const Key('scroll to end')),
        matching: find.text('· Waiting for approval'),
      ),
    );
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

  testWidgets('Initialize Git in the thread menu starts Git in a project '
      'outside Git', (tester) async {
    await show(tester);
    project.session.gitBackend.change(gitStatusOf(repository: false));
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Thread menu'));
    await tap(tester, find.text('Initialize Git'));
    expect(project.session.gitBackend.calls, contains('init'));
  });

  testWidgets('the permission menu of a running thread says when a change '
      'applies and that some providers must stop first', (tester) async {
    await show(tester);
    state.thread.permissions.value = BridgePermissions.autoAcceptEdits;
    await tester.pumpAndSettle();
    await tap(tester, find.text('Auto-accept edits'));
    expectNone(find.textContaining('Applies from your next message'));
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();

    state.thread.status.value = RunStatus.running;
    await tester.pumpAndSettle();
    await tap(tester, find.text('Auto-accept edits'));
    expectOne(
      find.text(
        'Applies from your next message. '
        'Some providers need the turn stopped first.',
      ),
    );
  });

  testWidgets('Initialize Git does nothing while the thread runs', (
    tester,
  ) async {
    await show(tester);
    project.session.gitBackend.change(gitStatusOf(repository: false));
    state.thread.status.value = RunStatus.running;
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Thread menu'));
    await tap(tester, find.text('Initialize Git'));
    expect(project.session.gitBackend.calls, isNot(contains('init')));
  });

  testWidgets(
    'Initialize Git in the thread menu is disabled with Initializing… '
    'while Git initializes',
    (tester) async {
      await show(tester);
      project.session.gitBackend.change(gitStatusOf(repository: false));
      final init = Completer<void>();
      project.session.gitBackend.gates['init'] = init;
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Thread menu'));
      await tester.pump();
      await tester.tap(find.text('Initialize Git'));
      await tester.pump();

      await tester.tap(find.byTooltip('Thread menu'));
      await tester.pump();
      expectOne(find.byTooltip('Initializing…'));

      init.complete();
      await tester.pumpAndSettle();
    },
  );

  testWidgets(
    'a thread in no project, or in a folder that is a Git repository, '
    'offers no Initialize Git',
    (tester) async {
      await show(
        tester,
        root: '/Users/ann/Library/Application Support/Liquid/Threads/2026-12-15 1200',
      );
      project.session.gitBackend.change(gitStatusOf(repository: false));
      await tester.pumpAndSettle();
      await tap(tester, find.byTooltip('Thread menu'));
      expectNone(find.text('Initialize Git'));

      await show(tester);
      await tap(tester, find.byTooltip('Thread menu'));
      expectNone(find.text('Initialize Git'));
    },
  );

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

  testWidgets('outside Git the right panel has no Diff or Pull request tab, '
      'the panel shortcut opens Files, and the Diff shortcut does nothing', (
    tester,
  ) async {
    await show(tester);
    project.session.gitBackend.change(gitStatusOf(repository: false));
    await tester.pumpAndSettle();
    await chord(tester, LogicalKeyboardKey.keyB, option: true);
    expectOne(find.byType(FilesPanel));
    expectNone(find.byKey(const Key('right panel tab Diff')));
    expectNone(find.byKey(const Key('right panel tab Pull request')));
    await chord(tester, LogicalKeyboardKey.keyD);
    expectNone(find.byType(DiffPanel));
  });

  testWidgets('a Diff tab open when the thread leaves Git shows Files', (
    tester,
  ) async {
    await show(tester);
    await chord(tester, LogicalKeyboardKey.keyD);
    expectOne(find.byType(DiffPanel));
    project.session.gitBackend.change(gitStatusOf(repository: false));
    await tester.pumpAndSettle();
    expectNone(find.byType(DiffPanel));
    expectOne(find.byType(FilesPanel));
  });

  testWidgets('the panel shortcut closes the Files that show in place of a '
      'Diff tab left behind by a non-Git thread', (tester) async {
    await show(tester);
    await chord(tester, LogicalKeyboardKey.keyD);
    project.session.gitBackend.change(gitStatusOf(repository: false));
    await tester.pumpAndSettle();
    expectOne(find.byType(FilesPanel));
    await chord(tester, LogicalKeyboardKey.keyB, option: true);
    expectNone(find.byType(FilesPanel));
  });

  testWidgets('a thread that becomes a Git thread adds Diff and Pull request '
      'after Files, and the tabs already shown do not move', (tester) async {
    await show(tester);
    project.session.gitBackend.change(gitStatusOf(repository: false));
    await tester.pumpAndSettle();
    await chord(tester, LogicalKeyboardKey.keyB, option: true);
    const before = ['Browser', 'Terminal', 'Files'];
    final left = [
      for (final label in before)
        tester.getTopLeft(find.byKey(Key('right panel tab $label'))).dx,
    ];

    project.session.gitBackend.change(gitStatusOf());
    await tester.pumpAndSettle();
    expect([
      for (final label in before)
        tester.getTopLeft(find.byKey(Key('right panel tab $label'))).dx,
    ], left);
    final files = tester.getTopLeft(
      find.byKey(const Key('right panel tab Files')),
    );
    final diff = tester.getTopLeft(
      find.byKey(const Key('right panel tab Diff')),
    );
    final pull = tester.getTopLeft(
      find.byKey(const Key('right panel tab Pull request')),
    );
    expect(diff.dx, greaterThan(files.dx));
    expect(pull.dx, greaterThan(diff.dx));
    expectOne(find.byType(FilesPanel));
  });

  testWidgets('opening a side page closes the one shown before it, and Close '
      'or Escape leaves it', (tester) async {
    await show(tester, gitProjects: const [acmeGitLabProject]);
    await tap(tester, find.byKey(const Key('sidebar usage')));
    expectOne(find.byType(UsagePage));
    await tap(tester, find.byKey(const Key('sidebar issues')));
    expectNone(find.byType(UsagePage));
    expectOne(find.byType(IssuesPage));
    await tap(tester, find.byTooltip('Close'));
    expectNone(find.byType(IssuesPage));
    expectOne(find.byType(ChatView));
    await tap(tester, find.byKey(const Key('sidebar usage')));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(find.byType(UsagePage));
    expectOne(find.byType(ChatView));
  });

  testWidgets('the Terminal tab follows the open thread: after a switch its '
      'terminals and their input belong to the new thread', (tester) async {
    await show(
      tester,
      threads: [
        threadOf('thread-1', title: 'Fix login'),
        threadOf('thread-2', title: 'Add tests'),
      ],
    );
    final first = project.session;
    await chord(tester, LogicalKeyboardKey.keyB, option: true);
    await tap(tester, find.byKey(const Key('right panel tab Terminal')));
    expect(first.calls, contains('terminal open term-1 80x24'));

    final second = FakeSession(id: 'thread-2');
    project.session = second;
    await tap(tester, find.text('Add tests'));
    await tap(tester, find.byKey(const Key('new terminal')));
    expect(second.calls, contains('terminal open term-1 80x24'));

    second.emitTerminal(
      'term-1',
      BridgeTerminalEvent(
        kind: BridgeTerminalKind.output,
        text: '% ',
        status: '',
        hasRunningSubprocess: false,
      ),
    );
    await tester.pumpAndSettle();
    tester
        .widget<TerminalView>(find.byType(TerminalView))
        .controller
        .sendText('ls');
    await tester.pumpAndSettle();
    expect(second.calls, contains('terminal write term-1 "ls"'));
    expect(
      first.calls.where((call) => call.startsWith('terminal open')),
      hasLength(1),
    );
    expect(
      first.calls.where((call) => call.startsWith('terminal write')),
      isEmpty,
    );
  });

  BrowserEngineFactory recording(List<FakeBrowserEngine> engines) => (report) {
    final engine = FakeBrowserEngine(report);
    engines.add(engine);
    return engine;
  };

  Future<void> showTwoThreads(
    WidgetTester tester,
    List<FakeBrowserEngine> engines,
  ) => show(
    tester,
    browser: recording(engines),
    threads: [
      threadOf('thread-1', title: 'Fix login'),
      threadOf('thread-2', title: 'Add tests'),
    ],
  );

  Future<void> openBrowser(WidgetTester tester) async {
    await chord(tester, LogicalKeyboardKey.keyB, option: true);
    await tap(tester, find.byKey(const Key('right panel tab Browser')));
  }

  Future<void> browseTo(WidgetTester tester, String address) async {
    await tap(tester, find.byKey(const Key('browser address')));
    await tester.enterText(find.byKey(const Key('browser address')), address);
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await tester.pumpAndSettle();
  }

  String addressText(WidgetTester tester) => tester
      .widget<TextField>(find.byKey(const Key('browser address')))
      .controller!
      .text;

  testWidgets('⌘L in the Browser selects its address, as T3\'s does, and '
      'elsewhere focuses the composer', (tester) async {
    await show(tester, browser: recording(<FakeBrowserEngine>[]));
    await openBrowser(tester);
    await browseTo(tester, 'example.com');
    await tap(tester, find.byKey(const Key('browser annotate')));
    await chord(tester, LogicalKeyboardKey.keyL);
    await tester.pumpAndSettle();
    final address = tester.widget<TextField>(
      find.byKey(const Key('browser address')),
    );
    expect(address.focusNode!.hasFocus, isTrue);
    expect(
      address.controller!.selection.extentOffset,
      addressText(tester).length,
    );
    address.focusNode!.unfocus();
    await tester.pumpAndSettle();
    await chord(tester, LogicalKeyboardKey.keyL);
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('composer')))
          .focusNode!
          .hasFocus,
      isTrue,
    );
  });

  testWidgets('each thread has its own Browser page, so a page loaded in one '
      'thread is not shown in another', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await showTwoThreads(tester, engines);
    final first = project.session;
    await openBrowser(tester);
    await browseTo(tester, 'example.com');
    expect(engines.single.loads, [Uri.parse('https://example.com')]);

    project.session = FakeSession(id: 'thread-2');
    await tap(tester, find.text('Add tests'));
    expect(addressText(tester), isEmpty);
    expect(engines.last.loads, isEmpty);

    project.session = first;
    await tap(tester, find.text('Fix login'));
    expect(addressText(tester), 'https://example.com');
  });

  testWidgets('a draft\'s Browser page moves to the thread the draft starts', (
    tester,
  ) async {
    final engines = <FakeBrowserEngine>[];
    await showTwoThreads(tester, engines);
    await openBrowser(tester);
    await chord(tester, LogicalKeyboardKey.keyN);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    state.chooseStartRoot(acmeRoot);
    await browseTo(tester, 'example.com');
    engines.last.navigated(
      BrowserStatus(url: Uri.parse('https://example.com')),
    );
    await tester.pump();
    expect(addressText(tester), 'https://example.com');
    await typeInComposer(tester, 'Hello agent');
    await tap(tester, find.byTooltip('Submit message'));
    expect(addressText(tester), 'https://example.com');
    expect(engines, hasLength(2));
  });

  testWidgets('deleting a thread disposes its Browser page, which then drops '
      'late reports, and leaving the shell disposes the rest', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await showTwoThreads(tester, engines);
    await openBrowser(tester);
    project.session = FakeSession(id: 'thread-2');
    await tap(tester, find.text('Add tests'));
    final second = engines.last;
    expect(second.disposed, isFalse);

    await state.delete('thread-2', worktree: false, root: acmeRoot);
    await tester.pumpAndSettle();
    expect(second.disposed, isTrue);
    expect(
      () => second.navigated(
        BrowserStatus(url: Uri.parse('https://late.example'), loading: true),
      ),
      returnsNormally,
    );

    await tester.pumpWidget(const SizedBox());
    expect(engines.first.disposed, isTrue);
  });

  testWidgets('archiving a thread disposes its Browser page, and archiving it '
      'again after a restore disposes the page it has then', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await showTwoThreads(tester, engines);
    final first = project.session;
    await openBrowser(tester);
    project.session = FakeSession(id: 'thread-2');
    await tap(tester, find.text('Add tests'));
    await browseTo(tester, 'example.com');
    final second = engines.last;
    project.session = first;
    await tap(tester, find.text('Fix login'));

    await state.archive('thread-2', root: acmeRoot, archived: true);
    await tester.pumpAndSettle();
    expect(second.disposed, isTrue);

    await state.archive('thread-2', root: acmeRoot, archived: false);
    project.session = FakeSession(id: 'thread-2');
    await state.openThread('thread-2', root: acmeRoot);
    await tester.pumpAndSettle();
    await browseTo(tester, 'example.com');
    final third = engines.last;
    expect(third, isNot(same(second)));
    project.session = first;
    await state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();

    await state.archive('thread-2', root: acmeRoot, archived: true);
    await tester.pumpAndSettle();
    expect(third.disposed, isTrue);
  });

  testWidgets('archiving the thread on screen keeps its Browser page', (
    tester,
  ) async {
    final engines = <FakeBrowserEngine>[];
    await showTwoThreads(tester, engines);
    await openBrowser(tester);
    await browseTo(tester, 'example.com');
    final shown = engines.last;
    shown.navigated(BrowserStatus(url: Uri.parse('https://example.com')));
    await tester.pumpAndSettle();

    await state.archive('thread-1', root: acmeRoot, archived: true);
    await tester.pumpAndSettle();
    expect(shown.disposed, isFalse);
    expect(addressText(tester), 'https://example.com');
  });

  Future<void> attachPick(
    WidgetTester tester,
    List<FakeBrowserEngine> engines, {
    required String comment,
  }) async {
    await openBrowser(tester);
    await browseTo(tester, 'example.com');
    await tap(tester, find.byKey(const Key('browser annotate')));
    engines.single.postPick(pickSelection());
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('browser annotation comment')),
      comment,
    );
    await tap(tester, find.byKey(const Key('browser annotation attach')));
  }

  testWidgets('the text field keeps two lines, and chips and files stay '
      'above it without shrinking it', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await show(tester, browser: recording(engines));
    final field = find.byKey(const Key('composer'));
    final twoLines = tester.getSize(field).height;
    await attachPick(tester, engines, comment: 'Make this larger.');
    await tester.pumpAndSettle();
    expect(tester.getSize(field).height, twoLines);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a long prompt scrolls inside the composer, which stays at most '
      '208 px tall and above its controls row at 520 px wide', (tester) async {
    await show(tester, size: Size(WsMetrics.widthSide + 520, 900));
    await typeInComposer(
      tester,
      [for (var line = 1; line <= 30; line++) 'line $line'].join('\n'),
    );
    expect(tester.takeException(), isNull);
    final field = find.byKey(const Key('composer'));
    expect(tester.getSize(field).height, lessThanOrEqualTo(208));
    expect(
      tester.getBottomLeft(field).dy,
      lessThanOrEqualTo(tester.getTopLeft(find.byType(SendButton)).dy),
    );
  });

  testWidgets('a review comment chip names its remove button, and its line '
      'range is not cut', (tester) async {
    await show(tester);
    state.thread.diff.comments.value = [
      BridgeReviewComment(
        sectionId: 'section-1',
        sectionTitle: 'Browser',
        filePath: 'lib/src/browser/browser_tab_with_long_name.dart',
        startIndex: 0,
        endIndex: 3,
        rangeLabel: '120 to 180',
        text: 'Rename this.',
        diff: '',
        fenceLanguage: 'diff',
      ),
    ];
    await tester.pumpAndSettle();
    expectOne(find.byTooltip('Remove review comment'));
    expect(
      tester
          .renderObject<RenderParagraph>(
            find.textContaining('120 to 180', findRichText: true),
          )
          .didExceedMaxLines,
      isFalse,
    );
  });

  testWidgets('a review comment is sent once, also when Send is clicked twice, '
      'and a refused message brings it back', (tester) async {
    await show(tester);
    final session = project.session;
    final comment = BridgeReviewComment(
      sectionId: 'section-1',
      sectionTitle: 'Browser',
      filePath: 'lib/main.dart',
      startIndex: 0,
      endIndex: 0,
      rangeLabel: '1',
      text: 'Rename this.',
      diff: '',
      fenceLanguage: 'diff',
    );
    state.thread.diff.comments.value = [comment];
    await tester.pumpAndSettle();
    final gate = session.gates['send'] = Completer<void>();
    await tester.tap(find.byType(SendButton));
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.byType(SendButton), warnIfMissed: false);
    await tester.pump();
    gate.complete();
    await tester.pumpAndSettle();
    expect(session.reviewComments, [comment]);
    expect(state.thread.diff.comments.value, isEmpty);

    state.thread.diff.comments.value = [comment];
    session.sendError = 'the agent is busy';
    await tester.pumpAndSettle();
    await tester.tap(find.byType(SendButton));
    await tester.pumpAndSettle();
    expect(state.thread.diff.comments.value, [comment]);
  });

  AssistantCitation citedIn(String thread) => AssistantCitation(
    environmentId: fakeEnvironment,
    threadId: thread,
    messageId: '1',
    text: 'Use the cache',
    start: 0,
    end: 13,
    prefix: '',
    suffix: '',
  );

  AssistantCitation quote() => citedIn(state.thread.session!.id);

  Finder composerPencil() => find.descendant(
    of: find.byKey(const Key('composer')),
    matching: find.byIcon(LucideIcons.pencil),
  );

  Future<void> citeQuote(WidgetTester tester, {bool comment = false}) async {
    await show(
      tester,
      transcript: comment ? [userMessage(1, 'Why slow?')] : const [],
    );
    await typeInComposer(tester, 'Why slow?  ');
    state.addCitation(quote());
    await tester.pumpAndSettle();
    if (comment) {
      await tester.tap(composerPencil());
      await tester.pumpAndSettle();
    }
  }

  Finder composerLabel() => find.descendant(
    of: find.byKey(const Key('composer')),
    matching: find.text('Use the cache'),
  );

  bool composerHasFocus(WidgetTester tester) => tester
      .widget<EditableText>(
        find.descendant(
          of: find.byKey(const Key('composer')),
          matching: find.byType(EditableText),
        ),
      )
      .focusNode
      .hasFocus;

  TextSelection composerSelection(WidgetTester tester) => tester
      .widget<TextField>(find.byKey(const Key('composer')))
      .controller!
      .selection;

  testWidgets('the pencil of a citation chip in the composer opens its comment '
      'editor, and the saved comment rewrites the chip and the sent link, with '
      'focus back after the chip', (tester) async {
    await citeQuote(tester, comment: true);
    await tester.enterText(
      find.byKey(const Key('citation-comment')),
      'Why not a channel?',
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expectOne(
      find.descendant(
        of: find.byKey(const Key('composer')),
        matching: find.text('Why not a channel?'),
      ),
    );
    expect(composerHasFocus(tester), isTrue);
    expect(
      composerSelection(tester),
      TextSelection.collapsed(offset: composerText(tester).length),
    );
    await tap(tester, find.byTooltip('Submit message'));
    expect(actions(), [
      'send Why slow?  ${assistantCitationLink(quote().withComment('Why not a channel?'))}',
    ]);
  });

  testWidgets('opening a queued message writes its prompt exactly, even when '
      'its citation differs from the draft only inside the link', (
    tester,
  ) async {
    final queued =
        'Compare ${assistantCitationLink(citedIn('thread-1').withComment('two'))}';
    await show(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      turns: [
        running(1),
        turnOf(2, status: BridgeTurnStatus.queued, prompt: queued),
      ],
    );
    await typeInComposer(tester, 'Compare ');
    state.addCitation(citedIn('thread-1').withComment('one'));
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Edit in the composer'));
    expect(composerText(tester), queued);
  });

  testWidgets('a comment saved after a failed send restored the draft lands on '
      'its chip in the restored draft', (tester) async {
    await show(tester, transcript: [userMessage(1, 'Why slow?')]);
    await typeInComposer(tester, 'Why slow?  ');
    final sending = Completer<void>();
    project.session.gates['send'] = sending;
    project.session.sendError = StateError('offline');
    await tap(tester, find.byTooltip('Submit message'));
    state.addCitation(quote());
    await tester.pumpAndSettle();
    await tester.tap(composerPencil());
    await tester.pumpAndSettle();
    sending.complete();
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('citation-comment')),
      'Why not a channel?',
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(
      composerText(tester),
      'Why slow?  \n\n'
      '${assistantCitationLink(quote().withComment('Why not a channel?'))}',
    );
  });

  testWidgets('a comment saved after its chip left the draft is dropped '
      'without an error', (tester) async {
    await citeQuote(tester, comment: true);
    tester
        .widget<TextField>(find.byKey(const Key('composer')))
        .controller!
        .value = const TextEditingValue(
      text: 'Why slow?',
    );
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('citation-comment')),
      'Why not a channel?',
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('citation-comment')));
    expect(composerText(tester), 'Why slow?');
  });

  Future<List<AssistantCitation>> citeWholeReply(
    WidgetTester tester,
    String text, {
    String? messageId,
  }) async {
    await show(
      tester,
      transcript: [
        userMessage(1, 'Why slow?'),
        chatItem(
          item(
            12,
            BridgeItemKind.assistantMessage,
            ended: true,
            messageId: messageId,
          ),
          1,
          text,
        ),
      ],
      turns: [turnOf(1)],
    );
    tester
        .state<SelectableRegionState>(
          find.descendant(
            of: find.byType(MarkdownView).last,
            matching: find.byType(SelectableRegion),
          ),
        )
        .selectAll(SelectionChangedCause.keyboard);
    await tester.pumpAndSettle();
    await tap(tester, find.widgetWithText(GhostButton, 'Cite'));
    await tester.pumpAndSettle();
    return [
      for (final cite in assistantCitationsIn(composerText(tester)))
        cite.citation,
    ];
  }

  testWidgets('a whole reply is cited once by the message id T3 Code knows it '
      'by, across paragraphs and with list markers as Flutter selects them', (
    tester,
  ) async {
    final reply = await citeWholeReply(
      tester,
      'Use the cache.\n\nThen retry.',
      messageId: 'msg-42',
    );
    expectNone(find.text('That selection cannot be cited.'));
    expect(reply.map((cite) => (cite.messageId, cite.text)), [
      ('msg-42', 'Use the cache.Then retry.'),
    ]);
    final list = await citeWholeReply(
      tester,
      '- Use the cache\n- Add an index',
      messageId: 'msg-7',
    );
    expect(list.map((cite) => cite.text), ['•Use the cache•Add an index']);
  });

  testWidgets('a reply without a T3 Code message id cannot be cited, and says '
      'so', (tester) async {
    expect(await citeWholeReply(tester, 'Use the cache first.'), isEmpty);
    expectOne(find.text('That selection cannot be cited.'));
  });

  testWidgets('a message with a cited quote is sent as its link, and the sent '
      'message shows the quote as a chip', (tester) async {
    await show(tester, transcript: [userMessage(1, 'Why slow?')]);
    await typeInComposer(tester, 'Why slow?  ');
    final cite = AssistantCitation(
      environmentId: 'env',
      threadId: state.thread.session!.id,
      messageId: '1',
      text: 'Use the cache',
      start: 0,
      end: 13,
      prefix: '',
      suffix: '',
    );
    state.addCitation(cite);
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Submit message'));
    expect(actions(), ['send Why slow?  ${assistantCitationLink(cite)}']);
  });

  testWidgets('a sent link shows as a citation chip, not as its link text', (
    tester,
  ) async {
    const cite = AssistantCitation(
      environmentId: 'env',
      threadId: 'thread-1',
      messageId: '1',
      text: 'Use the cache',
      start: 0,
      end: 13,
      prefix: '',
      suffix: '',
    );
    await show(
      tester,
      transcript: [userMessage(1, 'Why slow? ${assistantCitationLink(cite)}')],
    );
    expectOne(find.text('Use the cache'));
    expectNone(find.textContaining('t3-citation'));
    expectOne(find.text('Why slow?'));
  });

  testWidgets('a cited quote is one chip in the composer, with no row above '
      'it and no link text', (tester) async {
    await citeQuote(tester);
    final composer = find.byKey(const Key('composer'));
    expectOne(find.text('Use the cache'));
    expectOne(
      find.descendant(of: composer, matching: find.byIcon(LucideIcons.quote)),
    );
    expect(
      tester
          .state<EditableTextState>(
            find.descendant(of: composer, matching: find.byType(EditableText)),
          )
          .renderEditable
          .text!
          .toPlainText(),
      isNot(contains('t3-citation')),
    );
  });

  testWidgets('Backspace after a cited quote removes the whole link in one '
      'step, and nothing of it remains', (tester) async {
    await citeQuote(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
    await tester.pumpAndSettle();
    expect(composerText(tester), 'Why slow?  ');
    expectNone(find.text('Use the cache'));
    await tap(tester, find.byTooltip('Submit message'));
    expect(actions(), ['send Why slow?']);
  });

  testWidgets('the caret skips over a cited quote instead of entering it', (
    tester,
  ) async {
    await citeQuote(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('composer')))
          .controller!
          .selection,
      const TextSelection.collapsed(offset: 11),
    );
  });

  testWidgets('typing [ or inserting a citation right before a cited quote '
      'leaves the chip intact', (tester) async {
    await citeQuote(tester);
    final controller = tester
        .widget<TextField>(find.byKey(const Key('composer')))
        .controller!;

    void insertBeforeChip(String inserted) {
      final at = controller.text.indexOf('[');
      controller.selection = TextSelection.collapsed(offset: at);
      controller.value = TextEditingValue(
        text: controller.text.replaceRange(at, at, inserted),
        selection: TextSelection.collapsed(offset: at + inserted.length),
      );
    }

    insertBeforeChip('[');
    await tester.pumpAndSettle();
    expectOne(composerLabel());
    expect(controller.text, 'Why slow?  [${assistantCitationLink(quote())}');

    insertBeforeChip(
      assistantCitationLink(
        AssistantCitation(
          environmentId: 'env',
          threadId: state.thread.session!.id,
          messageId: '2',
          text: 'Second quote',
          start: 0,
          end: 12,
          prefix: '',
          suffix: '',
        ),
      ),
    );
    await tester.pumpAndSettle();
    expectOne(composerLabel());
    expectOne(find.text('Second quote'));
  });

  testWidgets(
    'a composing region is drawn underlined while a cited quote in the '
    'draft stays a chip',
    (tester) async {
      await citeQuote(tester);
      final field = find.byKey(const Key('composer'));
      final controller = tester.widget<TextField>(field).controller!;
      controller.value = controller.value.copyWith(
        composing: const TextRange(start: 0, end: 3),
      );
      await tester.pump();
      final underlined = <String>[];
      void collect(InlineSpan span) {
        if (span is! TextSpan) return;
        if (span.text != null &&
            span.style?.decoration == TextDecoration.underline) {
          underlined.add(span.text!);
        }
        span.children?.forEach(collect);
      }

      collect(
        tester
            .state<EditableTextState>(
              find.descendant(of: field, matching: find.byType(EditableText)),
            )
            .renderEditable
            .text!,
      );
      expect(underlined, ['Why']);
      expectOne(composerLabel());
    },
  );

  testWidgets("clicking a citation chip's label opens its source thread, not "
      'its comment editor', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await showTwoThreads(tester, engines);
    await typeInComposer(tester, 'Why slow?  ');
    state.addCitation(citedIn('thread-2'));
    await tester.pumpAndSettle();
    await tester.tap(composerLabel());
    await tester.pumpAndSettle();
    expect(project.calls, contains('open thread-2'));
    expectNone(find.byKey(const Key('citation-comment')));
  });

  testWidgets('Tab from a citation chip reaches its pencil, which Enter '
      'opens, and Tab from the pencil returns to the text after the chip', (
    tester,
  ) async {
    await citeQuote(tester);
    Focus.of(tester.element(composerLabel())).requestFocus();
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pumpAndSettle();
    expect(composerHasFocus(tester), isTrue);
    expect(
      composerSelection(tester),
      TextSelection.collapsed(offset: composerText(tester).length),
    );
    Focus.of(tester.element(composerLabel())).requestFocus();
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('citation-comment')));
  });

  testWidgets('a comment longer than T3 Code accepts in UTF-16 units cannot be '
      'saved, and one at the limit can', (tester) async {
    await citeQuote(tester, comment: true);
    await tester.enterText(
      find.byKey(const Key('citation-comment')),
      '😀' * 4001,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('citation-comment')));
    expectOne(find.text('Comments are limited to 8,000 characters.'));
    await tester.enterText(
      find.byKey(const Key('citation-comment')),
      '😀' * 4000,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('citation-comment')));
    expect(
      assistantCitationsIn(composerText(tester)).single.citation.comment,
      '😀' * 4000,
    );
  });

  testWidgets('a sent citation chip has no pencil, and its label opens its '
      'source thread', (tester) async {
    await show(
      tester,
      threads: [threadOf('thread-2', title: 'Add tests')],
      transcript: [
        userMessage(
          1,
          'Why slow? ${assistantCitationLink(citedIn('thread-2'))}',
        ),
      ],
    );
    expectNone(find.byIcon(LucideIcons.pencil));
    await tester.tap(find.text('Use the cache'));
    await tester.pumpAndSettle();
    expect(project.calls, contains('open thread-2'));
  });

  testWidgets('a chip made in one thread stays in that thread', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await showTwoThreads(tester, engines);
    await attachPick(tester, engines, comment: 'Make this larger.');
    final first = project.session;

    project.session = FakeSession(id: 'thread-2');
    await tap(tester, find.text('Add tests'));
    expectNone(find.text('Make this larger.'));
    await typeInComposer(tester, 'Please fix it');
    await tap(tester, find.byTooltip('Submit message'));
    expect(project.session.previewAnnotations, isEmpty);

    project.session = first;
    await tap(tester, find.text('Fix login'));
    expectOne(find.text('Make this larger.'));
  });

  bool uploaded() => project.calls.any((call) => call.startsWith('upload '));

  testWidgets('a screenshot stays with its chip: another thread neither '
      'uploads nor sends it, and its own thread does', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await showTwoThreads(tester, engines);
    await attachPick(tester, engines, comment: 'Make this larger.');
    await tester.pumpAndSettle();
    final first = project.session;

    project.session = FakeSession(id: 'thread-2');
    await tap(tester, find.text('Add tests'));
    await typeInComposer(tester, 'Please fix it');
    await tap(tester, find.byTooltip('Submit message'));
    expect(actions(), contains('send Please fix it'));
    expect(uploaded(), isFalse);

    project.session = first;
    await tap(tester, find.text('Fix login'));
    await typeInComposer(tester, 'Now this');
    await tap(tester, find.byTooltip('Submit message'));
    expect(actions(), contains('send Now this attachments=att-1'));
    expect(project.calls, contains(startsWith('upload preview-annotation-')));
  });

  testWidgets('a picked element with a comment attaches a chip above the '
      'composer, and removing it takes its screenshot with it', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await show(tester, browser: recording(engines));
    await attachPick(tester, engines, comment: 'Make this larger.');
    await tester.pumpAndSettle();
    expectOne(find.text('Make this larger.'));
    await tap(tester, find.byTooltip('Remove annotation'));
    expectNone(find.text('Make this larger.'));
    await typeInComposer(tester, 'Please fix it');
    await tap(tester, find.byTooltip('Submit message'));
    expect(actions(), contains('send Please fix it'));
    expect(uploaded(), isFalse);
  });

  testWidgets('a send that fails discards the screenshot it uploaded, and the '
      'chip brings it back', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await show(tester, browser: recording(engines));
    await attachPick(tester, engines, comment: 'Make this larger.');
    await tester.pumpAndSettle();
    project.session.sendError = StateError('offline');
    await typeInComposer(tester, 'Please fix it');
    await tap(tester, find.byTooltip('Submit message'));
    expect(project.discarded, ['att-1']);
    expectOne(find.text('Make this larger.'));
    project.session.sendError = null;
    await tap(tester, find.byTooltip('Submit message'));
    expect(actions(), contains('send Please fix it attachments=att-2'));
  });

  testWidgets('a sent chip leaves the composer at once, so it cannot be sent '
      'twice', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await show(tester, browser: recording(engines));
    await attachPick(tester, engines, comment: 'Make this larger.');
    final sending = Completer<void>();
    project.session.gates['send'] = sending;
    await typeInComposer(tester, 'Please fix it');
    await tap(tester, find.byTooltip('Submit message'));
    expectNone(find.text('Make this larger.'));
    sending.complete();
    await tester.pumpAndSettle();
    expect(actions(), contains('send Please fix it attachments=att-1'));
    expect(
      project.session.previewAnnotations.single.comment,
      'Make this larger.',
    );
    expectNone(find.text('Make this larger.'));
  });

  testWidgets('a chip made on a draft stays on screen when the draft starts', (
    tester,
  ) async {
    await show(tester);
    state.newSession();
    await tester.pumpAndSettle();
    state.annotate(
      BridgePreviewAnnotation(
        pageUrl: 'https://example.com',
        pageTitle: null,
        comment: 'Make this larger.',
        elements: const [],
        regionCount: 0,
        strokeCount: 0,
        styleChanges: const [],
      ),
      send: false,
    );
    await tester.pumpAndSettle();
    state.chooseStartRoot(acmeRoot);
    expect(await state.thread.send('Start it.'), isTrue);
    await tester.pumpAndSettle();
    expectOne(find.text('Make this larger.'));
  });

  testWidgets('Cmd-Enter in the comment box sends the annotation at once, '
      'with the composer text', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await show(tester, browser: recording(engines));
    await openBrowser(tester);
    await browseTo(tester, 'example.com');
    await typeInComposer(tester, 'Please fix it');
    await tap(tester, find.byKey(const Key('browser annotate')));
    engines.single.postPick(pickSelection());
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('browser annotation comment')),
      'Make this larger.',
    );
    await chord(tester, LogicalKeyboardKey.enter);
    expect(actions(), contains('send Please fix it attachments=att-1'));
    final sent = project.session.previewAnnotations.single;
    expect(sent.comment, 'Make this larger.');
    expect(
      project.calls,
      contains(startsWith('upload ${sent.screenshot} image image/png')),
      reason: 'the screenshot is uploaded under the name the annotation keeps',
    );
    expectNone(find.text('Make this larger.'));
  });

  testWidgets('Cmd-Enter in the comment box while a queued message is '
      'edited keeps the queued message and the annotation', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await show(
      tester,
      browser: recording(engines),
      transcript: [userMessage(1, 'Run the build')],
      turns: [
        running(1),
        turnOf(2, status: BridgeTurnStatus.queued, prompt: 'Add a test'),
      ],
    );
    await tap(tester, find.byTooltip('Edit in the composer'));
    await openBrowser(tester);
    await browseTo(tester, 'example.com');
    await tap(tester, find.byKey(const Key('browser annotate')));
    engines.single.postPick(pickSelection());
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('browser annotation comment')),
      'Make this larger.',
    );
    await chord(tester, LogicalKeyboardKey.enter);
    expect(actions().where((action) => action.startsWith('edit ')), isEmpty);
    expectOne(find.text(browserAnnotationsWhileEditing));
    await tap(tester, find.text('Cancel'));
    expectOne(find.text('Make this larger.'));
  });

  testWidgets('with an empty composer, a sent annotation goes out with the '
      'attachment prompt, as review comments do', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await show(tester, browser: recording(engines));
    await attachPick(tester, engines, comment: 'Make this larger.');
    await tap(tester, find.byTooltip('Submit message'));
    expect(actions().last, 'send $attachmentOnlyPrompt attachments=att-1');
    expect(project.session.previewAnnotations, hasLength(1));
  });

  testWidgets('a finished html_render call shows its page in the chat', (
    tester,
  ) async {
    final pages = <String>[];
    ItemTile.renderView = (page) {
      pages.add(page.html);
      return Text(page.html);
    };
    addTearDown(() => ItemTile.renderView = webKitHtmlRenderView);
    await show(tester, turns: [running(1)]);
    project.session.renderPages['thread-1-abc-html'] = '<p>Sales</p>';
    await emit(
      tester,
      (sequence) => event(
        BridgeEventKind.itemStarted,
        sequence,
        turn: 1,
        item: item(
          7,
          BridgeItemKind.dynamicToolCall,
          tool: 'mcp__t3-code__html_render',
        ),
      ),
    );
    expectNone(find.text('<p>Sales</p>'));
    await emit(
      tester,
      (sequence) => event(
        BridgeEventKind.itemUpdated,
        sequence,
        item: item(
          7,
          BridgeItemKind.dynamicToolCall,
          render: const BridgeHtmlRender(
            attachmentId: 'thread-1-abc-html',
            title: 'Sales',
            height: 300,
            heights: [],
          ),
        ),
      ),
    );
    expect(project.session.calls, contains('render page thread-1-abc-html'));
    expectOne(find.text('<p>Sales</p>'));
  });

  testWidgets('a send_to_user message shows as T3 Code words in the chat', (
    tester,
  ) async {
    await show(tester, turns: [running(1)]);
    await emit(
      tester,
      (sequence) => event(
        BridgeEventKind.itemStarted,
        sequence,
        turn: 1,
        item: item(
          8,
          BridgeItemKind.dynamicToolCall,
          tool: 'mcp__t3-code__send_to_user',
        ),
      ),
    );
    await emit(
      tester,
      (sequence) => event(
        BridgeEventKind.itemUpdated,
        sequence,
        item: item(
          8,
          BridgeItemKind.dynamicToolCall,
          sent: 'Here is the draft you asked for.',
        ),
      ),
    );
    expectOne(find.text('T3 Code'));
    expectOne(find.textContaining('Here is the draft you asked for.'));
  });

  Future<void> listServerTabs(
    WidgetTester tester,
    List<BridgeServerBrowserTab> tabs,
  ) async {
    project.session.browserTabUpdates.add(tabs);
    await tester.pumpAndSettle();
  }

  testWidgets('T3\'s server browser tabs sit after the Browser tab, titled '
      'like T3\'s, and close there', (tester) async {
    await show(tester, browser: recording(<FakeBrowserEngine>[]));
    await openBrowser(tester);
    await listServerTabs(tester, [
      browserTabOf('t1', title: 'Dashboard', url: 'http://localhost:3000/'),
      browserTabOf('t2', url: 'http://localhost:5173/'),
      browserTabOf('t3', agent: true, hidden: true),
    ]);
    expectOne(find.byKey(const Key('right panel server t1')));
    expectOne(find.text('Dashboard'));
    expectOne(find.text('localhost:5173'));
    expectNone(find.byKey(const Key('right panel server t3')));

    await tap(tester, find.text('Dashboard'));
    expectOne(find.byKey(const Key('server browser status')));
    await tap(tester, find.byTooltip('Close Dashboard'));
    expect(project.session.calls, contains('browser close t1'));
    expectNone(find.text('Dashboard'));
    expectOne(find.byKey(const Key('browser address')));
  });

  testWidgets('an agent\'s reveal floats its server tab over the chat unless '
      'Auto-show floating preview is off and the agent does not insist', (
    tester,
  ) async {
    final chat = ChatSettingsController();
    await show(tester, chat: chat, browser: recording(<FakeBrowserEngine>[]));
    await listServerTabs(tester, [
      browserTabOf('t1', agent: true, hidden: true),
    ]);
    await listServerTabs(tester, [
      browserTabOf('t1', agent: true, reveal: 'r1'),
    ]);
    expectOne(find.byKey(const Key('browser mini player')));
    expectOne(find.text('Connecting...'));
    await tap(tester, find.byTooltip('Close floating preview'));

    chat.change(chat.value.copyWith(autoShowFloatingPreview: false));
    await listServerTabs(tester, [
      browserTabOf('t1', agent: true, reveal: 'r1'),
      browserTabOf('t2', agent: true, hidden: true),
    ]);
    await listServerTabs(tester, [
      browserTabOf('t1', agent: true, reveal: 'r1'),
      browserTabOf('t2', agent: true, reveal: 'r2'),
    ]);
    expectNone(find.byKey(const Key('browser mini player')));
    await listServerTabs(tester, [
      browserTabOf('t1', agent: true, reveal: 'r3', revealForce: true),
      browserTabOf('t2', agent: true, reveal: 'r2'),
    ]);
    expectOne(find.byKey(const Key('server browser status')));
  });

  testWidgets('the Browser page moves to the agent host\'s browser and back '
      'to this computer', (tester) async {
    final engines = <FakeBrowserEngine>[];
    await show(tester, browser: recording(engines));
    await openBrowser(tester);
    await browseTo(tester, 'localhost:3000');
    engines.single.navigated(
      BrowserStatus(url: Uri.parse('http://localhost:3000')),
    );
    await tester.pump();
    project.session.onBrowserOpen = (url, _) =>
        browserTabOf('t9', url: url, title: 'App');
    await tap(tester, find.byKey(const Key('browser menu')));
    await tap(tester, find.text(openInServerBrowser));
    expect(
      project.session.calls,
      contains('browser open http://localhost:3000'),
    );
    expectOne(find.byKey(const Key('server browser status')));
    expect(engines.single.disposed, isTrue);

    await tap(tester, find.byKey(const Key('server browser menu')));
    await tap(tester, find.text(openOnThisComputer));
    expect(engines.last.loads, [Uri.parse('http://localhost:3000')]);
    expect(project.session.calls, contains('browser close t9'));
    expectOne(find.byKey(const Key('browser address')));
  });

  String? placeholder(WidgetTester tester) => tester
      .widget<TextField>(find.byKey(const Key('composer')))
      .decoration
      ?.hintText;

  GlassRim composerRim(WidgetTester tester) => tester
      .widget<Glass>(
        find
            .ancestor(
              of: find.byKey(const Key('composer')),
              matching: find.byType(Glass),
            )
            .first,
      )
      .rim;

  testWidgets('an agent thread keeps T3\'s placeholder on neutral glass', (
    tester,
  ) async {
    await show(tester);
    expect(placeholder(tester), 'Ask anything. @ files, \$ skills, / commands');
    expect(composerRim(tester), GlassRim.neutral);
  });

  testWidgets('a Tide thread asks Tide on violet glass', (tester) async {
    await show(tester, builtIn: true);
    expect(placeholder(tester), 'Ask Tide. @ mention, / commands');
    expect(composerRim(tester), GlassRim.tide);
  });

  testWidgets('Send is a 32 px round key with ↑ that names its action', (
    tester,
  ) async {
    await show(tester);
    await typeInComposer(tester, 'Hello agent');
    final send = find.byTooltip('Submit message');
    expect(tester.getSize(send), const Size.square(32));
    expectOne(
      find.descendant(of: send, matching: find.byIcon(LucideIcons.arrowUp)),
    );
    await tap(tester, send);
    expect(actions(), contains('send Hello agent'));
  });
}
