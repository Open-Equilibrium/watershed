import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/conversation_block.dart';
import 'package:liquid/src/agent/conversation_blocks.dart';
import 'package:liquid/src/agent/held_list.dart';
import 'package:liquid/src/agent/model_picker.dart';
import 'package:liquid/src/agent/permissions_menu.dart' show StartChip;
import 'package:liquid/src/agent/rail.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/side_chat.dart';
import 'package:liquid/src/workspace/document_find.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/diff/diff_settings.dart';
import 'package:liquid/src/rust/api/files.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/agent/tabs/tab_strip.dart';
import 'package:liquid/src/agent/usage_limits_panel.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/conversation.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'capabilities_workspace_fake.dart' show FakeCapabilities;
import 'chat_kit.dart';
import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart' show section, typeIn;
import 'pasted_keys_kit.dart';
import 'usage_kit.dart';

BridgeConversationThread conversationAt(
  String thread,
  String title, {
  String? address,
  String environment = fakeEnvironment,
}) => BridgeConversationThread(
  address: address,
  environment: environment,
  thread: thread,
  title: title,
);

BridgePasted _pasted(BridgePastedKind kind, String text, {String? source}) =>
    BridgePasted(
      kind: kind,
      paragraph: plainMarkdown('x', true).first.paragraph,
      language: '',
      text: text,
      source: source,
    );

class _SlowHost extends FakeAgentHost {
  var listings = 0;

  @override
  Future<List<BridgeHostThread>> threads() async {
    listings++;
    await Future<void>.delayed(const Duration(milliseconds: 20));
    return super.threads();
  }
}

class _Kit {
  _Kit(this.tester, {FakeAgentHost? host}) : host = host ?? FakeAgentHost() {
    this.host.threadList = [
      threadOf('thread-1', title: 'Fix login'),
      threadOf('thread-2', title: 'Add tests'),
      threadOf('thread-3', title: 'Old work', archived: true),
    ];
  }

  final WidgetTester tester;
  final FakeAgentHost host;
  final fake = FakeWorkspace();
  late final SessionState session;
  late final WorkspaceState workspace;
  late final String page;
  late final String area;

  FakeSession on(String thread, {String title = 'Session', int messages = 0}) =>
      host.sessions[thread] = FakeSession()
        ..sessionTitle = title
        ..current = snapshotOf(
          turns: [if (messages > 0) turnOf(1)],
          transcript: [
            for (var at = 0; at < messages; at++)
              chatItem(
                item(10 + at, BridgeItemKind.assistantMessage, ended: true),
                1,
                'Line $at of $thread',
              ),
          ],
        );

  Future<void> show(
    List<BridgeConversationThread?> conversations, {
    bool connected = true,
    String? text,
    bool capabilities = false,
    List<BridgePasted> Function(String text)? read,
  }) async {
    readPlainMarkdown();
    if (read != null) ChatMarkdown.read = read;
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    session = SessionState(connected ? host : null)..chooseStartRoot(acmeRoot);
    workspace = WorkspaceState(fake);
    workspace.open.value = await workspace.start();
    page = workspace.open.value!.page;
    area = workspace.open.value!.area;
    String? after;
    if (text != null) {
      after = (await workspace.apply(
        mutation(BridgeMutationKind.addSection, page: page, text: text),
      )).view;
    }
    for (final conversation in conversations) {
      after = (await workspace.apply(
        mutation(
          BridgeMutationKind.addConversationBlock,
          page: page,
          after: after,
          conversation: conversation,
        ),
      )).view;
    }
    fake.applied.clear();
    reopen();
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: AgentShell(
          state: session,
          workspace: workspace,
          capabilities: capabilities
              ? CapabilitiesState(FakeCapabilities(fake), workspace)
              : null,
        ),
      ),
    );
    await tester.pumpAndSettle();
    addTearDown(workspace.dispose);
    addTearDown(session.dispose);
  }

  String blockAt(int index) => fake.views[page]![index].block;

  BridgeConversation conversationOn(int index) =>
      fake.conversations[blockAt(index)]!;

  List<BridgeMutationKind> get kinds => [
    for (final change in fake.applied) change.kind,
  ];

  void reopen() => workspace.open.value = OpenPage(area, page);
}

Finder get tiles => find.byType(ConversationBlock);

Finder composerIn(Finder tile) =>
    find.descendant(of: tile, matching: find.byKey(const Key('composer')));

ScrollPosition pageScroll(WidgetTester tester) => tester
    .state<ScrollableState>(
      find.ancestor(of: tiles.first, matching: find.byType(Scrollable)).first,
    )
    .position;

ScrollPosition chatScroll(WidgetTester tester) =>
    tester.widget<HeldList>(find.byType(HeldList)).controller!.position;

void main() {
  testWidgets('a new thread in a Conversation Block takes one model', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.host.providerList = [
      providerOf(
        models: [modelOf('opus', 'Opus'), modelOf('sonnet', 'Sonnet')],
      ),
    ];
    await kit.show([null]);
    final chip = find.descendant(of: tiles, matching: find.byType(ModelMenu));
    await tester.tap(chip);
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.tap(find.byKey(const Key('model claudeAgent sonnet')));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<StartChip>(
            find.descendant(of: chip, matching: find.byType(StartChip)).first,
          )
          .label,
      'Sonnet',
    );
  });

  testWidgets(
    'a conversation on a Page answers, asks and stops like in Messages',
    (tester) async {
      final kit = _Kit(tester);
      final login = kit.on('thread-1', title: 'Fix login', messages: 1);
      await kit.show([conversationAt('thread-1', 'Fix login')]);
      expect(find.text('Line 0 of thread-1'), findsOneWidget);
      expect(find.text('Fix login  acme-api · This Mac'), findsOneWidget);

      await writeIn(tester, composerIn(tiles), 'Go on');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(login.calls, contains('send Go on'));

      login.emit(event(BridgeEventKind.turnStarted, 1, turn: 1));
      login.emit(
        event(
          BridgeEventKind.requestOpened,
          2,
          request: approvalOf('a1', prompt: 'rm one'),
        ),
      );
      await tester.pumpAndSettle();
      await tap(tester, find.text('Approve'));
      expect(login.calls, contains('respond a1 accept'));
      expect(kit.fake.applied, isEmpty);
    },
  );

  testWidgets('a new thread is kept on the Page after its first message, also '
      'when the Page was left', (tester) async {
    final kit = _Kit(tester);
    kit.host.session.sessionTitle = 'Ship it';
    await kit.show([null]);
    expect(find.text('New thread'), findsWidgets);
    expect(find.textContaining('What should we build'), findsWidgets);

    final gate = kit.host.gates['start'] = Completer();
    await writeIn(tester, composerIn(tiles), 'Ship it');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    kit.workspace.open.value = null;
    await tester.pump();
    expect(kit.fake.applied, isEmpty);

    final started = kit.host.startThreads.single;
    kit.host.threadList = [
      ...kit.host.threadList,
      threadOf(started, title: 'Ship it'),
    ];
    gate.complete();
    await tester.pumpAndSettle();
    expect(kit.conversationOn(0).thread, conversationAt(started, 'Ship it'));
    expect(kit.session.thread.draft, isTrue);
  });

  testWidgets('a message sent just before the Page is left still arrives', (
    tester,
  ) async {
    final kit = _Kit(tester);
    final login = kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    final gate = login.gates['permissions'] = Completer();
    await writeIn(tester, composerIn(tiles), 'Go on');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    gate.complete();
    await tester.pumpAndSettle();
    expect(login.calls, contains('send Go on'));
    expect(login.closed, isTrue);
  });

  testWidgets('/side in a conversation asks its question after the Page is '
      'gone', (tester) async {
    final kit = _Kit(tester);
    final login = kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    final forks = login.gates['sideChat'] = Completer();
    await writeIn(tester, composerIn(tiles), '/side why?');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    expect(tiles, findsNothing);
    expect(kit.session.open.value.thread, 'thread-1');
    forks.complete();
    await tester.pump();
    final side = login.sideChats.single;
    expect(kit.host.sessions[side]?.calls, contains('send why?'));
    await tester.pumpAndSettle();
    expect(login.closed, isTrue);
    expect(kit.host.calls, isNot(contains(startsWith('delete unused'))));
    expect(find.byType(SideChatPane), findsOneWidget);
  });

  Future<void> commandEnter(WidgetTester tester, {bool option = false}) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
    if (option) await tester.sendKeyDownEvent(LogicalKeyboardKey.alt);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    if (option) await tester.sendKeyUpEvent(LogicalKeyboardKey.alt);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
    await tester.pumpAndSettle();
  }

  testWidgets('⌘⏎ sends in a conversation and stays on the Page, and ⌘⌥⏎ sends '
      'there too and opens a new thread in its own tab', (tester) async {
    final kit = _Kit(tester);
    final login = kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    await writeIn(tester, composerIn(tiles), 'Go on');
    await commandEnter(tester);
    expect(login.calls, contains('send Go on'));
    expect(kit.workspace.open.value?.page, kit.page);
    expect(kit.conversationOn(0).thread!.thread, 'thread-1');

    await writeIn(tester, composerIn(tiles), 'Ship it');
    await commandEnter(tester, option: true);
    expect(login.calls, contains('send Ship it'));
    expect(kit.host.startThreads, isEmpty);
    expect(kit.workspace.open.value, isNull);
    expect(kit.session.thread.draft, isTrue);
    expect(kit.session.thread.startRoot.value, acmeRoot);
    expect(kit.conversationOn(0).thread!.thread, 'thread-1');
  });

  for (final option in [false, true]) {
    testWidgets('a new conversation starts on its Page with '
        '${option ? '⌘⌥⏎' : '⌘⏎'}', (tester) async {
      final kit = _Kit(tester);
      await kit.show([null]);
      await writeIn(tester, composerIn(tiles), 'Ship it');
      await commandEnter(tester, option: option);
      expect(kit.workspace.open.value?.page, kit.page);
      expect(
        kit.conversationOn(0).thread!.thread,
        kit.host.startThreads.single,
      );
    });
  }

  testWidgets('a prompt stashed in a conversation comes back in Messages', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    await writeIn(tester, composerIn(tiles), 'Plan the release');
    await chord(tester, LogicalKeyboardKey.meta, LogicalKeyboardKey.keyS);
    await tester.pumpAndSettle();
    expect(kit.session.stash.value.single.prompt, 'Plan the release');
  });

  testWidgets('files dropped on a conversation are attached there', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    final folder = Directory.systemTemp.createTempSync('block-drop');
    addTearDown(() => folder.deleteSync(recursive: true));
    final file = File('${folder.path}/notes.txt')..writeAsStringSync('abc');
    await dragFilesTo(
      tester,
      tester.getRect(find.byType(ChatView)).topCenter + const Offset(0, 80),
    );
    expectOne(find.text('Drop files to attach'));
    await tester.runAsync(
      () => nativeDrop(tester, 'performOperation', [file.path]),
    );
    final dropped = find.descendant(
      of: tiles,
      matching: find.text('notes.txt'),
    );
    await pumpUntil(tester, () => dropped.evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    expectOne(dropped);
  });

  testWidgets('⌘⇧M in a conversation opens its own models and keeps the Page', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    await tap(tester, composerIn(tiles));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
    await chord(tester, LogicalKeyboardKey.shift, LogicalKeyboardKey.keyM);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('model picker')));
    expect(kit.workspace.open.value?.page, kit.page);
  });

  testWidgets('unsent text of a new conversation outlives leaving the Page', (
    tester,
  ) async {
    final kit = _Kit(tester);
    await kit.show([null]);
    await writeIn(tester, composerIn(tiles), 'Half a thought');
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    kit.reopen();
    await tester.pumpAndSettle();
    expect(textIn(tester, composerIn(tiles)).controller.text, 'Half a thought');
  });

  testWidgets('choosing an existing thread stores only its reference', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-2', title: 'Add tests', messages: 1);
    await kit.show([null]);
    await writeIn(tester, composerIn(tiles), 'Look here first');
    await writeIn(tester, composerIn(tiles), 'Look here first\n${fakeKey()}');
    await tap(tester, find.byKey(const Key('choose thread')));
    expect(find.byKey(const ValueKey('conversation thread-3')), findsNothing);
    await tap(tester, find.byKey(const ValueKey('conversation thread-2')));
    expect(
      kit.conversationOn(0).thread,
      conversationAt('thread-2', 'Add tests'),
    );
    expect(kit.kinds, [BridgeMutationKind.setConversation]);
    expect(find.text('Line 0 of thread-2'), findsOneWidget);
    expect(
      textIn(tester, composerIn(tiles)).controller.text,
      'Look here first',
    );
    expect(keyChip('GITHUB_TOKEN'), findsOneWidget);
  });

  testWidgets('choosing the thread already shown changes nothing', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    final views = kit.workspace.currentPage.value!;
    Future<void> choose(String row) async {
      final rows = views.blockRows[views.at(0)!.id]!().whereType<MenuRow>();
      rows.first.onTap!();
      await tester.pumpAndSettle();
      await tap(tester, find.byKey(ValueKey('conversation $row')));
    }

    await choose('thread-1');
    await choose('new');
    expect(find.text('Line 0 of thread-1'), findsNothing);
    await choose('thread-1');
    expect(find.text('Line 0 of thread-1'), findsOneWidget);
    expect(kit.fake.applied, isEmpty);
  });

  testWidgets('a deleted, an archived and a restored thread say so', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([
      conversationAt('gone', 'Lost work'),
      conversationAt('thread-3', 'Old work'),
    ]);
    expect(find.text('This thread was deleted.'), findsOneWidget);
    expect(find.text('Lost work'), findsOneWidget);
    expect(find.text('This thread is archived.'), findsOneWidget);
    expect(composerIn(tiles), findsNothing);

    await tester.ensureVisible(find.text('Unarchive'));
    await tester.pump();
    await tap(tester, find.text('Unarchive'));
    expect(find.text('This thread is archived.'), findsNothing);
    expect(composerIn(tiles), findsOneWidget);
    expect(kit.host.calls, contains('open thread-3'));
  });

  testWidgets('a thread deleted while it is shown leaves its last title', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    kit.host.threadList = [];
    await kit.session.loadThreads();
    await tester.pumpAndSettle();
    expect(find.text('This thread was deleted.'), findsOneWidget);
    expect(find.text('Line 0 of thread-1'), findsNothing);
  });

  testWidgets(
    'a conversation without its agent host names it and comes back with it',
    (tester) async {
      final kit = _Kit(tester);
      kit.on('thread-1', title: 'Fix login', messages: 1);
      await kit.show([
        conversationAt('thread-1', 'Fix login', address: 'mini.local'),
        conversationAt('thread-9', 'Elsewhere', environment: 'env-other'),
      ], connected: false);
      await tester.pump(hostGrace);
      await tester.pumpAndSettle();
      expect(
        find.text(
          'This conversation runs on mini.local, which is not linked on this device.',
        ),
        findsOneWidget,
      );
      expect(find.textContaining('runs on another device'), findsOneWidget);

      await kit.session.addHost('mini.local', kit.host);
      await tester.pumpAndSettle();
      expect(find.text('Line 0 of thread-1'), findsOneWidget);
      expect(find.textContaining('runs on another device'), findsOneWidget);

      kit.workspace.open.value = null;
      await tester.pumpAndSettle();
      kit.session.failHost('mini.local', 'The host is asleep.');
      kit.reopen();
      await tester.pumpAndSettle();
      expect(find.textContaining('The host is asleep.'), findsWidgets);
      expect(composerIn(tiles), findsNothing);
    },
  );

  testWidgets(
    'several conversations waiting for one agent host all open when it '
    'answers',
    (tester) async {
      final host = _SlowHost();
      final kit = _Kit(tester, host: host);
      kit.on('thread-1', title: 'Fix login', messages: 1);
      kit.on('thread-2', title: 'Add tests', messages: 1);
      await kit.show([
        conversationAt('thread-1', 'Fix login'),
        conversationAt('thread-2', 'Add tests'),
      ], connected: false);
      unawaited(kit.session.addHost(null, host));
      for (var step = 0; step < 20; step++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
      expect(find.text('Line 0 of thread-1'), findsOneWidget);
      expect(find.text('Line 0 of thread-2'), findsOneWidget);
      expect(host.listings, lessThan(5));
    },
  );

  testWidgets('a conversation comes back after a look at Capabilities', (
    tester,
  ) async {
    final kit = _Kit(tester);
    final login = kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([
      conversationAt('thread-1', 'Fix login'),
    ], capabilities: true);
    await tap(tester, find.byTooltip('Capabilities'));
    expect(login.closed, isTrue);
    await tap(tester, inside(find.byType(Rail), find.text('Library')));
    expect(tester.takeException(), isNull);
    expect(find.text('Line 0 of thread-1'), findsOneWidget);
  });

  testWidgets('the same thread twice on a Page stays one conversation', (
    tester,
  ) async {
    final kit = _Kit(tester);
    final login = kit.on('thread-1', title: 'Fix login');
    await kit.show([
      conversationAt('thread-1', 'Fix login'),
      conversationAt('thread-1', 'Fix login'),
    ]);
    await writeIn(tester, composerIn(tiles).first, 'Once');
    await tester.pump();
    for (final at in [0, 1]) {
      expect(textIn(tester, composerIn(tiles).at(at)).controller.text, 'Once');
    }
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(login.calls.where((call) => call == 'send Once'), hasLength(1));
    expect(find.text('Once'), findsNothing);
  });

  testWidgets('only conversations in view follow their thread', (tester) async {
    final kit = _Kit(tester);
    kit.host.threadList = [
      for (var at = 0; at < 8; at++)
        threadOf('conversation-$at', title: 'Conversation $at'),
    ];
    final sessions = [
      for (var at = 0; at < 8; at++)
        kit.on('conversation-$at', title: 'Conversation $at'),
    ];
    await kit.show([
      for (var at = 0; at < 8; at++)
        conversationAt('conversation-$at', 'Conversation $at'),
    ]);
    bool followed(int at) =>
        kit.host.calls.contains('open conversation-$at') &&
        !sessions[at].closed;
    expect((followed(0), followed(7)), (true, false));
    pageScroll(tester).jumpTo(pageScroll(tester).maxScrollExtent);
    await tester.pumpAndSettle();
    expect((followed(0), followed(7)), (false, true));

    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    expect(sessions[7].closed, isTrue);
  });

  testWidgets('the wheel stays with what it started on', (tester) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 60);
    kit.on('thread-2', title: 'Add tests');
    await kit.show([
      conversationAt('thread-1', 'Fix login'),
      conversationAt('thread-2', 'Add tests'),
      conversationAt('thread-2', 'Add tests'),
    ], text: 'Above');
    final page = pageScroll(tester);
    final conversation = chatScroll(tester);
    final over = tester.getCenter(find.byType(HeldList));
    var clock = const Duration(seconds: 1);
    Future<void> wheel(double by, {Offset? at, int after = 16}) async {
      clock += Duration(milliseconds: after);
      final pointer = TestPointer(1, PointerDeviceKind.mouse)
        ..hover(at ?? over, timeStamp: clock);
      await tester.sendEventToBinding(
        pointer.scroll(Offset(0, by), timeStamp: clock),
      );
      await tester.pump();
    }

    await wheel(-120);
    expect((page.pixels, conversation.pixels), (0, 120));
    await wheel(-1000000);
    final top = conversation.pixels;
    expect(top, conversation.maxScrollExtent);
    await wheel(-60);
    await wheel(60);
    await wheel(1000000);
    await wheel(60);
    expect((page.pixels, conversation.pixels), (0, 0));

    await wheel(60, at: tester.getCenter(composerIn(tiles.first)), after: 400);
    expect(page.pixels, 60);
    await wheel(-60);
    expect((page.pixels, conversation.pixels), (0, 0));
    await wheel(-60, after: 400);
    expect((page.pixels, conversation.pixels), (0, 60));
  });

  testWidgets(
    'the keyboard enters a conversation, leaves it and passes it by',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final kit = _Kit(tester);
      kit.on('thread-1', title: 'Fix login', messages: 1);
      await kit.show([conversationAt('thread-1', 'Fix login')]);
      bool typing() => textIn(tester, composerIn(tiles)).focus.hasPrimaryFocus;
      String? focused() => FocusManager.instance.primaryFocus?.debugLabel;
      expect(find.bySemanticsLabel('Conversation, Fix login'), findsOneWidget);

      for (var press = 0; press < 60 && focused() != 'Conversation'; press++) {
        await key(tester, LogicalKeyboardKey.tab);
      }
      expect(focused(), 'Conversation');
      await key(tester, LogicalKeyboardKey.enter);
      expect(typing(), isTrue);
      await key(tester, LogicalKeyboardKey.escape);
      expect((typing(), focused()), (false, 'Conversation'));
      await key(tester, LogicalKeyboardKey.tab);
      expect(
        find
            .ancestor(
              of: find.byWidget(
                FocusManager.instance.primaryFocus!.context!.widget,
              ),
              matching: tiles,
            )
            .evaluate(),
        isEmpty,
      );
      semantics.dispose();
    },
  );

  testWidgets('a question answered elsewhere leaves the focus on the Page', (
    tester,
  ) async {
    final kit = _Kit(tester);
    final login = kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')], text: 'Above');
    login.emit(
      event(
        BridgeEventKind.requestOpened,
        1,
        request: questionsOf('q1', const [
          BridgeQuestion(
            id: 'where',
            header: 'where',
            question: 'Where to?',
            options: ['Here'],
            descriptions: [''],
            multiSelect: false,
            custom: true,
          ),
        ]),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(section(0));
    await tester.pumpAndSettle();
    final before = FocusManager.instance.primaryFocus;
    login.emit(event(BridgeEventKind.requestResolved, 2, requestId: 'q1'));
    await tester.pumpAndSettle();
    expect(FocusManager.instance.primaryFocus, before);
  });

  testWidgets('the height is kept on the Page', (tester) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 1);
    kit.on('thread-2', title: 'Add tests');
    await kit.show([
      conversationAt('thread-1', 'Fix login'),
      conversationAt('thread-2', 'Add tests'),
    ]);
    double below() =>
        tester.getTopLeft(tiles.at(1)).dy - tester.getTopLeft(tiles.first).dy;
    final before = below();
    await tester.drag(
      find.byKey(const Key('conversation height')).first,
      const Offset(0, 100),
      touchSlopY: 0,
      kind: PointerDeviceKind.mouse,
    );
    await tester.pumpAndSettle();
    expect(below(), before + 100);
    expect(kit.conversationOn(0).height, defaultConversationHeight + 100);
    await tester.drag(
      find.byKey(const Key('conversation height')).first,
      const Offset(0, -900),
      touchSlopY: 0,
      kind: PointerDeviceKind.mouse,
    );
    await tester.pumpAndSettle();
    expect(kit.conversationOn(0).height, minConversationHeight);
    expect(below(), before - defaultConversationHeight + minConversationHeight);
  });

  testWidgets('a renamed thread renames the Block once', (tester) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix the login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    expect(kit.kinds, [BridgeMutationKind.followConversationTitle]);
    expect(kit.conversationOn(0).thread!.title, 'Fix the login');
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    kit.reopen();
    await tester.pumpAndSettle();
    expect(kit.kinds, hasLength(1));
  });

  testWidgets('a conversation opens in Messages', (tester) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    await tap(tester, find.byKey(const Key('open conversation')));
    expect(kit.workspace.open.value, isNull);
    expect(kit.session.thread.key.thread, 'thread-1');
    expect(tiles, findsNothing);
    expect(find.text('Line 0 of thread-1'), findsOneWidget);
  });

  testWidgets(
    'a command in a conversation runs in the terminal of its thread',
    (tester) async {
      final kit = _Kit(tester);
      kit.on('thread-2', title: 'Add tests');
      final login = kit.on('thread-1', title: 'Fix login');
      login.current = snapshotOf(
        transcript: [
          chatItem(
            item(10, BridgeItemKind.assistantMessage, ended: true),
            1,
            '```sh\nnpm test\n```',
          ),
        ],
      );
      await kit.show([conversationAt('thread-1', 'Fix login')]);
      await tap(tester, find.byTooltip('Run in terminal'));
      expect(kit.session.thread.key.thread, 'thread-1');
      expect(login.calls, contains(startsWith('terminal open term-1')));
    },
  );

  testWidgets(
    'the terminal of a worktree setup opens in the thread that owns it',
    (tester) async {
      final kit = _Kit(tester);
      kit.on('thread-2', title: 'Add tests');
      final login = kit.on('thread-1', title: 'Fix login');
      login.current = snapshotOf(
        transcript: [userMessage(1, 'Fix the login')],
        activity: const BridgeThreadActivity(
          background: [],
          setup: BridgeWorktreeSetup(
            phase: BridgeSetupPhase.failed,
            script: BridgeSetupScript(
              name: 'Install',
              command: 'npm ci',
              terminal: 'setup-install',
            ),
            stages: [
              BridgeSetupStage(
                kind: BridgeSetupStageKind.script,
                status: BridgeSetupStatus.failed,
              ),
            ],
          ),
        ),
      );
      await kit.show([conversationAt('thread-1', 'Fix login')]);
      await tap(tester, find.text('Open terminal'));
      expect(kit.session.thread.key.thread, 'thread-1');
      expect(login.calls, contains(startsWith('terminal open setup-install')));
    },
  );

  testWidgets('a conversation opened in Messages leaves the Page in its tab', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    Finder tab(String title) =>
        find.descendant(of: find.byType(TabStrip), matching: find.text(title));

    await tester.tap(find.byTooltip('Open in Messages'));
    await tester.pumpAndSettle();
    expectOne(tab('Fix login'));
    expect(kit.workspace.open.value, isNull);
    await tester.tap(tab('Untitled'));
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value?.page, kit.page);
    expectOne(tiles);
    expectOne(tab('Fix login'));
  });

  testWidgets('another thread and Delete are in the menu of the Block', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    final views = kit.workspace.currentPage.value!;
    final rows = views.blockRows[views.at(0)!.id]!().whereType<MenuRow>();
    expect(
      [for (final row in rows) row.label],
      ['Choose another thread…', 'Delete'],
    );
    rows.first.onTap!();
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const ValueKey('conversation new')));
    expect(find.textContaining('What should we build'), findsWidgets);
    expect(kit.fake.applied, isEmpty);
  });

  testWidgets('an earlier version shows the reference and opens no thread', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login');
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    kit.host.calls.clear();
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Material(
          child: WorkspacePage(
            state: kit.workspace,
            open: OpenPage(kit.area, kit.page),
            version: true,
            conversation: (views, view) => ConversationBlock(
              views: views,
              view: view,
              conversations: ConversationBlocks(
                onTerminal: (_) {},
                main: kit.session,
                onDiff: (_) {},
                onHosts: () {},
                onRun: (_) {},
                diffSettings: DiffSettingsController(),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('Fix login'), findsOneWidget);
    expect(tiles, findsNothing);
    expect(kit.host.calls, isEmpty);
  });

  testWidgets(
    '/conversation adds a Conversation Block and starts typing in it',
    (tester) async {
      final kit = _Kit(tester);
      await kit.show(const [], text: '');
      await tester.tap(section(0));
      await tester.pump();
      await typeIn(tester, '/');
      await typeIn(tester, 'conversation');
      await key(tester, LogicalKeyboardKey.enter);
      expect(kit.kinds, contains(BridgeMutationKind.addConversationBlock));
      expect(tiles, findsOneWidget);
      expect(textIn(tester, composerIn(tiles)).focus.hasPrimaryFocus, isTrue);
    },
  );

  testWidgets(
    'two conversations of threads with one id on two agent hosts each '
    'find, reply, load, stop and resume on their own',
    (tester) async {
      final kit = _Kit(tester);
      final studio = FakeAgentHost()
        ..environment = 'studio'
        ..threadList = [threadOf('thread-1', title: 'Fix login')];
      FakeSession answering(FakeAgentHost host, String text) =>
          host.sessions['thread-1'] = FakeSession()
            ..sessionTitle = 'Fix login'
            ..media['out/plan.png'] = BridgeFileAsset(
              mimeType: 'image/png',
              bytes: base64Decode(
                'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
              ),
            )
            ..current = snapshotOf(
              transcript: [
                chatItem(
                  item(
                    12,
                    BridgeItemKind.assistantMessage,
                    ended: true,
                    messageId: 'msg-12',
                    sizes: const [
                      BridgeMediaSize(
                        source: 'out/plan.png',
                        width: 40,
                        height: 40,
                      ),
                    ],
                  ),
                  1,
                  text,
                ),
              ],
              turns: [turnOf(1)],
              activity: BridgeThreadActivity(
                background: const [
                  BridgeBackgroundTask(
                    id: 'watch',
                    kind: BridgeBackgroundKind.command,
                    label: 'npm run watch',
                    awaited: false,
                    needsYou: false,
                  ),
                ],
                limit: BridgeLimitPause(
                  resetMs: DateTime(2100).millisecondsSinceEpoch,
                  schedulable: true,
                  snoozed: false,
                  items: Int64List(0),
                ),
              ),
            );
      final sessions = [
        answering(kit.host, 'Answer here'),
        answering(studio, 'Answer from the studio'),
      ];
      await kit.show(
        [
          conversationAt('thread-1', 'Fix login'),
          conversationAt(
            'thread-1',
            'Fix login',
            address: 'studio.local',
            environment: 'studio',
          ),
        ],
        read: (text) => [
          ...plainMarkdown(text, true),
          if (text.startsWith('Answer'))
            _pasted(BridgePastedKind.image, 'Plan', source: 'out/plan.png'),
        ],
      );
      await kit.session.addHost('studio.local', studio);
      await tester.pumpAndSettle();

      final environments = [fakeEnvironment, 'studio'];
      for (final (index, own) in sessions.indexed) {
        final tile = tiles.at(index);
        final other = sessions[1 - index];
        Finder inTile(Finder finder) =>
            find.descendant(of: tile, matching: finder);
        await tester.ensureVisible(tile);
        await tester.pumpAndSettle();
        final before = [...other.calls];
        expect(
          own.calls.where((call) => call == 'media out/plan.png'),
          hasLength(1),
        );

        await tap(tester, inTile(find.text('Stop')));
        await tap(tester, inTile(find.text('Resume at reset')));
        expect(
          own.calls,
          containsAll(['stop', 'recover resume=true snooze=null']),
        );

        await tap(tester, composerIn(tile));
        await chord(tester, LogicalKeyboardKey.meta, LogicalKeyboardKey.keyF);
        expectOne(find.byType(DocumentFind));
        await tester.enterText(
          inTile(find.byKey(const Key('document find field'))),
          'studio',
        );
        await tester.pumpAndSettle();
        expectOne(inTile(find.text(index == 0 ? '0/0' : '1/1')));
        await key(tester, LogicalKeyboardKey.escape);

        final answer = inTile(find.textContaining('Answer', findRichText: true))
            .first;
        await tester.ensureVisible(answer);
        await tester.pumpAndSettle();
        final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
        await mouse.addPointer(location: tester.getCenter(answer));
        await tester.pumpAndSettle();
        await tap(tester, inTile(find.byTooltip('Reply to this response')));
        await mouse.removePointer();
        expectOne(find.text('Replying to'));
        expectOne(inTile(find.text('Replying to')));
        await writeIn(tester, composerIn(tile), 'Why $index?');
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.pumpAndSettle();
        expect(
          own.calls.where((call) => call.startsWith('send ')).single,
          allOf(contains(environments[index]), endsWith('Why $index?')),
        );
        expect(other.calls, before);
      }
    },
  );

  void report(_Kit kit, int accounts) => kit.host.limitsList = [
    for (var at = 0; at < accounts; at++)
      limitsOf(
        instance: at == 0 ? 'claude' : 'claude-$at',
        windows: const [
          BridgeUsageWindow(
            id: 'five_hour',
            kind: 'session',
            usedPercent: 75,
            label: 'Session',
            remainingPercent: 25,
          ),
          BridgeUsageWindow(
            id: 'seven_day',
            kind: 'weekly',
            usedPercent: 40,
            label: 'Weekly',
            remainingPercent: 60,
          ),
        ],
        credits: creditsOf(available: 2),
      ),
  ];

  Future<void> showLimits(WidgetTester tester, Finder tile) async {
    await tester.ensureVisible(composerIn(tile));
    await writeIn(tester, composerIn(tile), '/usage-limits ');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
  }

  Finder limitsIn(Finder tile, Finder finder) => find.descendant(
    of: find.descendant(of: tile, matching: find.byType(UsageLimitsBanner)),
    matching: finder,
  );

  testWidgets('a reset credit in use in one conversation is not offered in '
      'another', (tester) async {
    final kit = _Kit(tester);
    for (final (thread, title) in [
      ('thread-1', 'Fix login'),
      ('thread-2', 'Add tests'),
    ]) {
      kit.on(thread, title: title).chosen = choiceOf('claude-opus-5-5');
    }
    report(kit, 1);
    await kit.show([
      conversationAt('thread-1', 'Fix login'),
      conversationAt('thread-2', 'Add tests'),
    ]);
    await showLimits(tester, tiles.first);
    await showLimits(tester, tiles.last);
    await tester.ensureVisible(tiles.first);
    await tester.pumpAndSettle();
    final gate = kit.host.gates['useResetCredit'] = Completer<void>();
    final use = limitsIn(tiles.first, find.text('Use reset'));
    await tester.ensureVisible(use);
    await tap(tester, use);
    await tap(tester, find.text('Use credit'));
    final other = tester.widget<SecondaryButton>(
      limitsIn(tiles.last, find.byType(SecondaryButton)),
    );
    expect(other.label, 'Using…');
    expect(other.onPressed, isNull);
    gate.complete();
    await tester.pumpAndSettle();
  });

  testWidgets('limits leave the prompt of the lowest conversation usable', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 1).chosen = choiceOf(
      'claude-opus-5-5',
    );
    report(kit, 3);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    await tester.drag(
      find.byKey(const Key('conversation height')),
      const Offset(0, -900),
      touchSlopY: 0,
      kind: PointerDeviceKind.mouse,
    );
    await tester.pumpAndSettle();
    expect(kit.conversationOn(0).height, minConversationHeight);
    final plain = tester.getSize(composerIn(tiles));
    await showLimits(tester, tiles);
    expectOne(limitsIn(tiles, find.text('3 accounts')));
    expect(tester.getSize(composerIn(tiles)), plain);
    expectOne(composerIn(tiles).hitTestable());
    expectOne(limitsIn(tiles, find.text('Use reset').first).hitTestable());
  });

  testWidgets('⌘F finds in the conversation that has the focus', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 2);
    kit.on('thread-2', title: 'Add tests', messages: 3);
    await kit.show([
      conversationAt('thread-1', 'Fix login'),
      conversationAt('thread-2', 'Add tests'),
    ]);
    await chord(tester, LogicalKeyboardKey.meta, LogicalKeyboardKey.keyF);
    expectNone(find.byType(DocumentFind));

    await tap(tester, composerIn(tiles.first));
    await chord(tester, LogicalKeyboardKey.meta, LogicalKeyboardKey.keyF);
    expectOne(find.byType(DocumentFind));
    expectOne(
      find.descendant(of: tiles.first, matching: find.byType(DocumentFind)),
    );
    await tester.enterText(
      find.byKey(const Key('document find field')),
      'line',
    );
    await tester.pumpAndSettle();
    expectOne(find.text('1/2'));
    expect(kit.workspace.open.value?.page, kit.page);

    await key(tester, LogicalKeyboardKey.escape);
    expectNone(find.byType(DocumentFind));
  });

  testWidgets('a reply chosen in one of two views of a thread shows in both, '
      'keeps the focus where it was chosen and is sent once', (tester) async {
    final kit = _Kit(tester);
    final login = kit.on('thread-1', title: 'Fix login')
      ..current = snapshotOf(
        turns: [turnOf(1)],
        transcript: [
          chatItem(
            item(
              12,
              BridgeItemKind.assistantMessage,
              ended: true,
              messageId: 'msg-12',
            ),
            1,
            'Use the cache.',
          ),
        ],
      );
    await kit.show([
      conversationAt('thread-1', 'Fix login'),
      conversationAt('thread-1', 'Fix login'),
    ]);
    final first = tiles.first;
    bool typingIn(Finder tile) =>
        textIn(tester, composerIn(tile)).focus.hasPrimaryFocus;
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(
      location: tester.getCenter(
        find.descendant(
          of: first,
          matching: find.text('Use the cache.', findRichText: true),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tap(
      tester,
      find.descendant(
        of: first,
        matching: find.byTooltip('Reply to this response'),
      ),
    );
    expect(find.text('Replying to'), findsNWidgets(2));
    expect((typingIn(first), typingIn(tiles.last)), (true, false));

    await writeIn(tester, composerIn(first), 'Why?');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    final sent = login.calls.where((call) => call.startsWith('send '));
    expect(sent.single, allOf(contains('msg-12'), endsWith('Why?')));
    expectNone(find.text('Replying to'));

    await writeIn(tester, composerIn(tiles.last), 'And then?');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(login.calls, contains('send And then?'));
  });

  testWidgets(
    'a table that grows wide in a short conversation leaves the wheel to the '
    'Page',
    (tester) async {
      final kit = _Kit(tester);
      final login = kit.on('thread-1', title: 'Fix login')
        ..current = snapshotOf(
          turns: [turnOf(1)],
          transcript: [
            chatItem(item(12, BridgeItemKind.assistantMessage), 1, 'narrow'),
          ],
        );
      kit.on('thread-2', title: 'Add tests');
      await kit.show(
        [
          conversationAt('thread-1', 'Fix login'),
          conversationAt('thread-2', 'Add tests'),
          conversationAt('thread-2', 'Add tests'),
        ],
        read: (text) => text.startsWith('narrow')
            ? [_pasted(BridgePastedKind.table, '$text | b\n1 | 2')]
            : plainMarkdown(text, true),
      );
      expectOne(find.byType(Table));
      login.emit(
        event(
          BridgeEventKind.contentDelta,
          2,
          turn: 1,
          item: item(12, BridgeItemKind.assistantMessage),
          text: ' wide' * 60,
        ),
      );
      await tester.pumpAndSettle();
      expect(chatScroll(tester).maxScrollExtent, 0);
      final pointer = TestPointer(1, PointerDeviceKind.mouse)
        ..hover(tester.getCenter(find.byType(HeldList)));
      await tester.sendEventToBinding(pointer.scroll(const Offset(0, 60)));
      await tester.pump();
      expect(pageScroll(tester).pixels, 60);
    },
  );
}
