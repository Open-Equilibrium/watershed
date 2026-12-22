import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/command_output.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/tabs/sliding_tabs.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/notifications/notification_settings.dart';
import 'package:liquid/src/rust/api/command_output.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/session/private_text.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';

import 'fake_backend.dart';
import 'fake_browser.dart';
import 'focus_kit.dart';

BridgeTurn runningTurn(int number, {String prompt = '', int? startedMs}) =>
    turnOf(
      number,
      status: BridgeTurnStatus.running,
      prompt: prompt,
      startedMs: startedMs,
    );

BridgeTurn queuedTurn(int number, String prompt) =>
    turnOf(number, status: BridgeTurnStatus.queued, prompt: prompt);

BridgeItem commandItem(
  int id,
  String line, {
  bool ended = true,
  bool stopped = false,
}) => item(
  id,
  BridgeItemKind.commandExecution,
  tool: 'bash',
  target: line,
  ended: ended,
  stopped: stopped,
);

BridgeTranscriptItem command(
  int id,
  int turn,
  String line, {
  String out = '',
  bool stopped = false,
}) => chatItem(commandItem(id, line, stopped: stopped), turn, out);

BridgeTranscriptItem thought(int id, String text) =>
    chatItem(item(id, BridgeItemKind.reasoning, ended: true), 1, text);

void readPlainMarkdown() {
  SectionMarkdown.read = plainMarkdown;
  ChatMarkdown.read = (text) => plainMarkdown(text, true);
  StoredCommandOutput.read = (output) => BridgeCommandOutput(
    text: output,
    styles: const [],
    firstLine: 0,
    truncated: false,
    running: false,
  );
}

void runIdleTasksAtOnce(WidgetTester tester) {
  final strategy = tester.binding.schedulingStrategy;
  addTearDown(() => tester.binding.schedulingStrategy = strategy);
  tester.binding.schedulingStrategy = ({
    required priority,
    required scheduler,
  }) => true;
}

Future<ChatBench> showChat(
  WidgetTester tester, {
  List<BridgeTranscriptItem> transcript = const [],
  List<BridgeTurn> turns = const [],
  List<BridgeRequest> requests = const [],
  Size size = const Size(1600, 900),
  bool builtIn = false,
  List<BridgeThreadSummary> threads = const [],
  ChatSettingsController? chat,
  ShortcutSettings? shortcuts,
  NotificationSettingsController? notifications,
  String root = acmeRoot,
  List<BridgeHostProject> gitProjects = const [acmeGitProject],
  String? open = 'thread-1',
  void Function(FakeAgentHost host)? prepare,
  DateTime Function()? clock,
  PrivateText? privateText,
}) async {
  await tester.pumpWidget(const SizedBox());
  runIdleTasksAtOnce(tester);
  await tester.binding.setSurfaceSize(size);
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
    const MethodChannel('liquid/image'),
    (_) async => null,
  );
  final host = FakeAgentHost()
    ..threadList = threads
    ..gitProjectList = gitProjects;
  host.session
    ..current = snapshotOf(
      transcript: transcript,
      turns: turns,
      requests: requests,
    )
    ..turnList = turns
    ..chosen = choiceOf('claude-opus-5-5')
    ..sessionTitle = 'Login work'
    ..isBuiltIn = builtIn;
  prepare?.call(host);
  final bench = ChatBench(
    tester,
    host,
    SessionState(host, chatSettings: chat, privateText: privateText),
  )..shortcuts = shortcuts;
  if (clock != null) bench.state.clock = clock;
  await tester.pump();
  bench.state.chooseStartRoot(root);
  await bench.state.loadStart();
  if (open != null) await bench.state.openThread(open, root: root);
  await bench.show(chat, notifications);
  return bench;
}

Future<ChatBench> showTwoThreads(
  WidgetTester tester, {
  List<BridgeTranscriptItem> transcript = const [],
}) => showChat(
  tester,
  transcript: transcript,
  threads: [
    threadOf('thread-1', title: 'Fix login'),
    threadOf('thread-2', title: 'Add tests'),
  ],
);

class ChatBench {
  ChatBench(this.tester, this.host, this.state);

  final WidgetTester tester;
  final FakeAgentHost host;
  final SessionState state;
  final engines = <FakeBrowserEngine>[];
  ShortcutSettings? shortcuts;
  var _sequence = 0;

  FakeBrowserEngine _engine(BrowserReport report, String profile) {
    final engine = FakeBrowserEngine(
      report,
      (report) => _engine(report, 'adopted'),
      profile,
    );
    engines.add(engine);
    return engine;
  }

  FakeSession get session => host.session;

  FakeGit get git => session.gitBackend;

  List<String> get actions => actionsOf(session);

  static List<String> actionsOf(FakeSession session) => [
    for (final call in session.calls)
      if (!call.startsWith('changes')) call,
  ];

  Future<void> show([
    ChatSettingsController? chat,
    NotificationSettingsController? notifications,
  ]) => pumpApp(
    tester,
    AgentShell(
      state: state,
      parseDiff: parsePatch,
      chatSettings: chat,
      shortcuts: switch (shortcuts) {
        final shortcuts? => ShortcutController.memory(shortcuts),
        null => null,
      },
      notifications: notifications,
      browserEngine: _engine,
    ),
  );

  Future<void> emit(
    BridgeEventKind kind, {
    int? turn,
    BridgeItem? item,
    String? text,
    BridgeRequest? request,
    String? requestId,
  }) async {
    session.emit(
      event(
        kind,
        ++_sequence,
        turn: turn,
        item: item,
        text: text,
        request: request,
        requestId: requestId,
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> setTurns(List<BridgeTurn> turns) {
    session.turnList = turns;
    return emit(BridgeEventKind.turnsChanged);
  }

  Future<void> setActivity(BridgeThreadActivity activity) async {
    session.emit(
      event(BridgeEventKind.activityChanged, ++_sequence, activity: activity),
    );
    await tester.pump();
    await tester.pump();
  }

  Future<void> setGit(BridgeGitStatus status) async {
    git.change(status);
    await tester.pumpAndSettle();
  }

  Future<void> open(String thread, [FakeSession? opened]) async {
    host.session = opened ?? FakeSession(id: thread);
    await state.openThread(thread, root: acmeRoot);
    await tester.pumpAndSettle();
  }

  Future<void> pick(String title, FakeSession opened) {
    host.session = opened;
    return tap(tester, find.text(title));
  }

  Future<void> startDraft() async {
    await press(LogicalKeyboardKey.keyN);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    state.chooseStartRoot(acmeRoot);
    await tester.pumpAndSettle();
  }

  Finder get composer => find.byKey(const Key('composer'));

  Finder inComposer(Finder finder) =>
      find.descendant(of: composer, matching: finder);

  TextEditingController get draft =>
      tester.widget<TextField>(composer).controller!;

  bool get composerFocused => tester
      .widget<EditableText>(inComposer(find.byType(EditableText)))
      .focusNode
      .hasFocus;

  SendButton get submitButton =>
      tester.widget<SendButton>(find.byType(SendButton));

  Future<void> type(String text) async {
    await tester.enterText(composer, text);
    await tester.pumpAndSettle();
  }

  static final attach = find.byTooltip('Attach files or a folder');

  Future<void> attachFiles() => attachFilesIn(tester);

  static Future<void> attachFilesIn(WidgetTester tester) async {
    await tap(tester, attach);
    await tap(tester, find.text('Files…'));
  }

  Future<void> submit([String? text]) async {
    if (text != null) await type(text);
    await tap(tester, find.byTooltip('Submit message'));
  }

  Future<void> enter(String text) async {
    await type(text);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
  }

  Future<void> press(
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

  Future<void> openMenu(String title) =>
      tap(tester, find.text(title).first, buttons: kSecondaryButton);

  Future<void> choose(String title, List<String> entries) async {
    await openMenu(title);
    for (final entry in entries) {
      await tap(tester, find.text(entry));
    }
  }

  Future<void> hover(Finder finder) async {
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: tester.getCenter(finder));
    addTearDown(mouse.removePointer);
    await tester.pumpAndSettle();
  }

  Future<void> wheel(double by) async {
    tester.binding.handlePointerEvent(
      PointerScrollEvent(
        position: tester.getCenter(find.byType(ChatView)),
        scrollDelta: Offset(0, by),
      ),
    );
    await tester.pumpAndSettle();
  }

  Finder get header => find.byKey(const Key('session-header'));

  Finder inHeader(String text) =>
      find.descendant(of: header, matching: find.text(text));

  Finder tab(String label) => find.descendant(
    of: find.descendant(
      of: find.byKey(const Key('right panel')),
      matching: find.byType(SlidingTabs<String>),
    ),
    matching: find.byWidgetPredicate(
      (widget) =>
          widget is Text && (widget.semanticsLabel ?? widget.data) == label,
    ),
  );

  Future<void> togglePanel() => press(LogicalKeyboardKey.keyB, option: true);

  Future<void> openPanel(String label) async {
    final add = find.byKey(const Key('add panel surface'));
    if (add.evaluate().isEmpty) await togglePanel();
    final launcher = find.byKey(Key('open $label'));
    if (launcher.evaluate().isNotEmpty) return tap(tester, launcher);
    await tap(tester, add);
    await tap(tester, find.byKey(Key('add $label')));
  }

  Future<void> openBrowserIn(String profile) async {
    final add = find.byKey(const Key('add panel surface'));
    if (add.evaluate().isEmpty) await togglePanel();
    final launcher = find.byKey(const Key('open Browser in a profile'));
    if (launcher.evaluate().isNotEmpty) {
      await tap(tester, launcher);
    } else {
      await tap(tester, add);
      await tap(tester, find.bySemanticsLabel('Open browser in a profile'));
    }
    await tap(tester, find.text(profile).last);
  }

  static final address = find.byKey(const Key('browser address'));

  String get addressText => tester.widget<TextField>(address).controller!.text;

  Future<void> browseTo(String url) async {
    await tap(tester, address);
    await tester.enterText(address, url);
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await tester.pumpAndSettle();
  }

  Future<void> pickElement(String comment) async {
    await openPanel('Browser');
    await browseTo('example.com');
    await tap(tester, find.byKey(const Key('browser annotate')));
    engines.single.postPick(pickSelection());
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('browser annotation comment')),
      comment,
    );
  }

  Future<void> attachPick(String comment) async {
    await pickElement(comment);
    await tap(tester, find.byKey(const Key('browser annotation attach')));
    await tester.pumpAndSettle();
  }
}

Future<void> pumpUntil(WidgetTester tester, bool Function() done) async {
  final waited = Stopwatch()..start();
  while (!done()) {
    expect(waited.elapsed, lessThan(const Duration(seconds: 20)));
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 5)),
    );
    await tester.pump();
  }
}

Future<void> nativeDrop(
  WidgetTester tester,
  String method,
  Object? args,
) async {
  await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
    'desktop_drop',
    const StandardMethodCodec().encodeMethodCall(MethodCall(method, args)),
    (_) {},
  );
  await tester.pump();
}

Future<void> dragFilesTo(WidgetTester tester, Offset at) async {
  await nativeDrop(tester, 'entered', [at.dx, at.dy]);
  await nativeDrop(tester, 'updated', [at.dx, at.dy]);
}
