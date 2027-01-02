import 'dart:async';
import 'dart:io';
import 'dart:ui' show AppExitResponse;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/conversation_block.dart';
import 'package:liquid/src/agent/conversation_blocks.dart';
import 'package:liquid/src/agent/model_picker.dart';
import 'package:liquid/src/agent/permissions_menu.dart' show StartChip;
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/usage_limits_panel.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/diff/diff_settings.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/private_text.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_page.dart';
import 'package:liquid/src/workspace/document_find.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'chat_kit.dart';
import 'core_workspace.dart';
import 'fake_backend.dart';
import 'fake_private_text.dart';
import 'focus_kit.dart';
import 'pasted_keys_kit.dart';
import 'thread_browser_test.dart' show linkTo;
import 'usage_kit.dart';

ConversationThread conversationAt(
  String thread,
  String title, {
  String? address,
  String environment = fakeEnvironment,
}) => ConversationThread(
  address: address,
  environment: environment,
  thread: thread,
  title: title,
);

class _Kit(final WidgetTester tester, {FakeAgentHost? host}) {
  this : host = host ?? FakeAgentHost() {
    this.host.threadList = [
      threadOf('thread-1', title: 'Fix login'),
      threadOf('thread-2', title: 'Add tests'),
      threadOf('thread-3', title: 'Old work', archived: true),
    ];
  }

  final FakeAgentHost host;
  bool quit = false;
  final core = CoreWorkspace();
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
                item(10 + at, .assistantMessage, ended: true),
                1,
                'Line $at of $thread',
              ),
          ],
        );

  Future<void> show(
    List<ConversationThread?> conversations, {
    PrivateText? texts,
    bool connected = true,
    String? text,
    bool capabilities = false,
    List<BridgePasted> Function(String text)? read,
  }) async {
    readPlainMarkdown();
    if (read != null) ChatMarkdown.read = read;
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    session = SessionState(connected ? host : null, privateText: texts)
      ..chooseStartRoot(acmeRoot);
    await texts?.load();
    workspace = WorkspaceState(core.bridge);
    workspace.open.value = await workspace.start();
    page = workspace.open.value!.page;
    area = workspace.open.value!.area;
    String? after;
    if (text != null) {
      after = (await workspace.apply(
        mutation(.addSection, page: page, text: text),
      )).view;
    }
    for (final conversation in conversations) {
      after = (await workspace.apply(
        mutation(
          .addConversationBlock,
          page: page,
          after: after,
          conversation: conversation,
        ),
      )).view;
    }
    core.applied.clear();
    reopen();
    await showAlone(
      tester,
      AgentShell(
        state: session,
        workspace: workspace,
        capabilities: capabilities
            ? CapabilitiesState(core.bridge, workspace)
            : null,
      ),
    );
    await tester.pumpAndSettle();
    addTearDown(() async {
      if (quit) return;
      await session.dispose();
      await workspace.dispose();
    });
  }

  String blockAt(int index) => core.viewsOf(page)[index].block;

  Conversation conversationOn(int index) =>
      core.ask(.conversation, page: page, block: blockAt(index)).conversation!;

  List<BridgeMutationKind> get kinds => [
    for (final change in core.applied) change.kind,
  ];

  void reopen() => workspace.open.value = OpenPage(area, page);
}

Finder get tiles => find.byType(ConversationBlock);

Finder composerIn(Finder tile) =>
    find.descendant(of: tile, matching: find.byKey(const Key('composer')));

void main() {
  Future<FakeAgentHost> restart(
    _Kit kit,
    FakePrivateText store,
    String root, {
    bool lateLoad = false,
    String? typed,
    void Function(Map<String, dynamic>)? change,
  }) async {
    final tester = kit.tester;
    AppExitResponse? exit;
    unawaited(
      tester.binding.handleRequestAppExit().then((result) => exit = result),
    );
    await answer(tester, 'Quit', () => exit != null, render: false);
    expect(exit, AppExitResponse.exit);
    kit.quit = true;
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
    if (change != null) store.changeDraft(change);
    final texts = PrivateText(() async => store);
    final host = FakeAgentHost()
      ..threadList = kit.host.threadList
      ..projectList = [acmeGitProject];
    final next = SessionState(host, privateText: texts)..chooseStartRoot(root);
    addTearDown(next.dispose);
    if (!lateLoad) await texts.load();
    final workspace = WorkspaceState(kit.core.bridge);
    addTearDown(workspace.dispose);
    workspace.open.value = await workspace.start();
    workspace.open.value = OpenPage(kit.area, kit.page);
    await showAlone(tester, AgentShell(state: next, workspace: workspace));
    if (lateLoad) {
      await tester.pumpAndSettle();
      if (typed != null) await writeIn(tester, composerIn(tiles), typed);
      await texts.load();
    }
    expect(next.unsentDrafts, isEmpty);
    await tester.pumpAndSettle();
    if (typed == null) {
      expect(next.composerDrafts.unsent.values.single.text, 'New task');
    }
    return host;
  }

  testWidgets('a pending first message returns to its Block on quit', (
    tester,
  ) async {
    final kit = _Kit(tester);
    final store = FakePrivateText();
    await kit.show([null], texts: PrivateText(() async => store));
    await writeIn(tester, composerIn(tiles), 'New task');
    kit.host.gates['start'] = Completer<void>();
    await tester.tap(composerIn(tiles));
    await keyAndPump(tester, .enter);
    expect(kit.host.startThreads, hasLength(1));
    await restart(kit, store, acmeRoot);
    expect(textIn(tester, composerIn(tiles)).controller.text, 'New task');
  });

  testWidgets('new conversation draft stays over the earlier thread', (
    tester,
  ) async {
    final kit = _Kit(tester)..on('thread-1', title: 'Fix login', messages: 1);
    final store = FakePrivateText();
    await kit.show([
      conversationAt('thread-1', 'Fix login'),
    ], texts: PrivateText(() async => store));
    final views = kit.workspace.currentPage.value!;
    views.blockRows[views.at(0)!.id]!().whereType<MenuRow>().first.onTap!();
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const ValueKey('conversation new')));
    tester
        .widget<ChatView>(inside(tiles, find.byType(ChatView)))
        .state
        .chooseStartRoot(null);
    await tester.pumpAndSettle();
    await writeIn(tester, composerIn(tiles), 'New task');
    await restart(kit, store, acmeRoot, lateLoad: true);
    expect(textIn(tester, composerIn(tiles)).controller.text, 'New task');
  });

  testWidgets('a fresh Block cannot inherit a removed Chat project', (
    tester,
  ) async {
    final kit = _Kit(tester);
    await kit.show([null]);
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    await kit.session.addProject(acmeRoot);
    kit.session.composerDrafts.replace('Saved in Chat');
    await kit.session.removeProject(acmeRoot);
    kit.reopen();
    await tester.pumpAndSettle();
    await writeIn(tester, composerIn(tiles), 'Separate work');
    await keyAndPump(tester, .enter);
    expect(kit.host.startRoots, isEmpty);
    expect(textIn(tester, composerIn(tiles)).controller.text, 'Separate work');
  });

  testWidgets('a new conversation keeps its project with its draft', (
    tester,
  ) async {
    final kit = _Kit(tester);
    final store = FakePrivateText();
    await kit.show([null], texts: PrivateText(() async => store));
    SessionState beside() =>
        tester.widget<ChatView>(inside(tiles, find.byType(ChatView))).state;
    expect(beside().startRoot.value, acmeRoot);
    await writeIn(tester, composerIn(tiles), 'New task');
    final host = await restart(kit, store, '/work/web');
    expect(textIn(tester, composerIn(tiles)).controller.text, 'New task');
    expect(beside().startRoot.value, acmeRoot);
    await tester.tap(composerIn(tiles));
    await keyAndPump(tester, .enter);
    expect(host.startRoots, [acmeRoot]);
  });

  for (final damaged in [false, true]) {
    testWidgets(
      'a Block keeps text with a missing or damaged start ($damaged)',
      (tester) async {
        final kit = _Kit(tester);
        final store = FakePrivateText();
        await kit.show([null], texts: PrivateText(() async => store));
        await writeIn(tester, composerIn(tiles), 'New task');
        final host = await restart(
          kit,
          store,
          '/work/web',
          change: (entry) {
            if (damaged) {
              entry['start'] = {'root': 7};
            } else {
              entry.remove('start');
            }
          },
        );
        expect(textIn(tester, composerIn(tiles)).controller.text, 'New task');
        await tester.tap(composerIn(tiles));
        await keyAndPump(tester, .enter);
        expect(host.startRoots, isEmpty);
      },
    );
  }

  testWidgets('late Block text waits for an empty composer', (tester) async {
    final kit = _Kit(tester);
    final store = FakePrivateText();
    await kit.show([null], texts: PrivateText(() async => store));
    await writeIn(tester, composerIn(tiles), 'New task');
    final host = await restart(
      kit,
      store,
      '/work/web',
      lateLoad: true,
      typed: 'Another task',
    );
    expect(textIn(tester, composerIn(tiles)).controller.text, 'Another task');
    await typeInto(tester, composerIn(tiles), '');
    await tap(tester, inside(tiles, find.byTooltip('Edit in the composer')));
    expect(textIn(tester, composerIn(tiles)).controller.text, 'New task');
    await keyAndPump(tester, .enter);
    expect(host.startRoots, isEmpty);
  });

  testWidgets('only a visible conversation records a visit', (tester) async {
    final kit = _Kit(tester);
    final first = kit.on('thread-1');
    kit.on('thread-2');
    final last = kit.on('thread-3');
    kit.host.threadList = [for (var i = 1; i <= 3; i++) threadOf('thread-$i')];
    await kit.show([
      for (var i = 1; i <= 3; i++) conversationAt('thread-$i', 'Thread $i'),
    ]);
    expect(first.visits, 1);
    expect(last.visits, 0);
    first.tell(turnsChanged(1, [turnOf(1)]));
    last.tell(turnsChanged(1, [turnOf(1)]));
    await tester.pumpAndSettle();
    expect(first.visits, 2);
    expect(last.visits, 0);
  });

  testWidgets('a vanished conversation cannot open another thread’s Diff', (
    tester,
  ) async {
    final kit = _Kit(tester)
      ..on('thread-1')
      ..on('thread-2');
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    await kit.session.openThread('thread-2', root: acmeRoot);
    await tester.pumpAndSettle();
    final chat = tester.widget<ChatView>(
      find.descendant(of: tiles, matching: find.byType(ChatView)),
    );
    kit.host.threadList = [threadOf('thread-2')];
    await kit.session.loadThreads();
    chat.onOpenDiff!(1);
    await tester.pumpAndSettle();
    expect(kit.session.thread.key.thread, 'thread-2');
    expect(find.byKey(const Key('right panel')), findsNothing);
  });

  testWidgets('the status bar follows work in a visible conversation', (
    tester,
  ) async {
    final kit = _Kit(tester);
    final login = kit.on('thread-1', title: 'Fix login');
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    login.tell(turnsChanged(1, [turnOf(1, status: .running)]));
    await tester.pumpAndSettle();
    expectOne(find.text('● running'));
    login.tell(turnsChanged(2, [turnOf(1)]));
    await tester.pumpAndSettle();
    expectOne(find.text('● idle'));
  });

  testWidgets('the first press survives the conversation focus frame', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    final press = await tester.startGesture(
      tester.getCenter(find.byKey(const Key('open conversation'))),
    );
    await tester.pumpAndSettle();
    await press.up();
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value, isNull);
  });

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
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.tap(find.byKey(const Key('model claudeAgent sonnet')));
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<StartChip>(inside(chip, find.byType(StartChip)).first)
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
      expectTexts(['Line 0 of thread-1', 'Fix login  acme-api · This Mac']);
      FocusNode focused() => FocusManager.instance.primaryFocus!;
      for (var press = 0; press < 60; press++) {
        if (focused().debugLabel == 'Conversation') break;
        await key(tester, .tab);
      }
      expect(focused().debugLabel, 'Conversation');
      await key(tester, .tab);
      expect(
        focused().context!.findAncestorWidgetOfExactType<ConversationBlock>(),
        isNull,
      );

      await writeIn(tester, composerIn(tiles), 'Go on');
      await tester.sendKeyEvent(.enter);
      await tester.pumpAndSettle();
      expect(login.calls, contains('send Go on'));

      login.emit(event(.turnStarted, 1, turn: 1));
      login.emit(
        event(.requestOpened, 2, request: approvalOf('a1', prompt: 'rm one')),
      );
      await tester.pumpAndSettle();
      await tap(tester, find.text('Approve'));
      expect(login.calls, contains('respond a1 accept'));
      expect(kit.core.applied, isEmpty);
      await tap(tester, find.byKey(const Key('open conversation')));
      expect(kit.workspace.open.value, isNull);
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
    await keyAndPump(tester, .enter);
    kit.workspace.open.value = null;
    await tester.pump();
    expect(kit.core.applied, isEmpty);

    final started = kit.host.startThreads.single;
    kit.host.threadList = [
      ...kit.host.threadList,
      threadOf(started, title: 'Ship it'),
    ];
    await letArrive(tester, gate);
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
    await keyAndPump(tester, .enter);
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    await letArrive(tester, gate);
    expect(login.calls, contains('send Go on'));
    expect(login.closed, isTrue);
  });

  Future<void> commandEnter(WidgetTester tester, {bool option = false}) async {
    await tester.sendKeyDownEvent(.meta);
    if (option) await tester.sendKeyDownEvent(.alt);
    await tester.sendKeyEvent(.enter);
    if (option) await tester.sendKeyUpEvent(.alt);
    await tester.sendKeyUpEvent(.meta);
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

  testWidgets(
    'a conversation stashes its prompt, takes dropped files and offers another thread and Delete',
    (tester) async {
      final kit = _Kit(tester);
      kit.on('thread-1', title: 'Fix login', messages: 1);
      await kit.show([conversationAt('thread-1', 'Fix login')]);
      await writeIn(tester, composerIn(tiles), 'Plan the release');
      await chord(tester, .meta, .keyS);
      await tester.pumpAndSettle();
      expect(kit.session.stash.value.single.prompt, 'Plan the release');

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
      await answer(
        tester,
        'The dropped file',
        () => dropped.evaluate().isNotEmpty,
      );
      await tester.pumpAndSettle();
      expectOne(dropped);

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
      expect(kit.core.applied, isEmpty);
    },
  );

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

    final views = kit.workspace.currentPage.value!;
    views.blockRows[views.at(0)!.id]!().whereType<MenuRow>().first.onTap!();
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const ValueKey('conversation thread-2')));
    expect(kit.kinds, [BridgeMutationKind.setConversation]);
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
    expectTexts(['This thread was deleted.', 'Lost work']);
    expect(find.text('This thread is archived.'), findsOneWidget);
    expect(composerIn(tiles), findsNothing);

    await tester.ensureVisible(find.text('Unarchive'));
    await tester.pump();
    await tap(tester, find.text('Unarchive'));
    expect(find.text('This thread is archived.'), findsNothing);
    expect(composerIn(tiles), findsOneWidget);
    expect(kit.host.calls, contains('open thread-3'));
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
      kind: .mouse,
    );
    await tester.pumpAndSettle();
    expect(below(), before + 100);
    expect(kit.conversationOn(0).height, defaultConversationHeight + 100);
    await tester.drag(
      find.byKey(const Key('conversation height')).first,
      const Offset(0, -900),
      touchSlopY: 0,
      kind: .mouse,
    );
    await tester.pumpAndSettle();
    expect(kit.conversationOn(0).height, minConversationHeight);
    expect(below(), before - defaultConversationHeight + minConversationHeight);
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
            item(10, .assistantMessage, ended: true),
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

  testWidgets('a local address in a conversation opens in the Browser of its '
      'thread', (tester) async {
    final kit = _Kit(tester);
    final other = kit.on('thread-2', title: 'Add tests');
    final login = kit.on('thread-1', title: 'Fix login', messages: 1);
    await kit.show([
      conversationAt('thread-1', 'Fix login'),
    ], read: (text) => [linkTo('http://localhost:3000/', 'App')]);
    await tester.tapOnText(find.textRange.ofSubstring('App'));
    await tester.pumpAndSettle();
    expect(kit.session.thread.key.thread, 'thread-1');
    expect(login.calls, contains(startsWith('browser open http://localhost')));
    expect(other.calls, isNot(contains(startsWith('browser open'))));
  });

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
          setup: WorktreeSetup(
            phase: .failed,
            script: SetupScript(
              name: 'Install',
              command: 'npm ci',
              terminal: 'setup-install',
            ),
            stages: [SetupStage(kind: .script, status: .failed, tail: [])],
            handedOff: false,
          ),
        ),
      );
      await kit.show([conversationAt('thread-1', 'Fix login')]);
      await tap(tester, find.text('Open terminal'));
      expect(kit.session.thread.key.thread, 'thread-1');
      expect(login.calls, contains(startsWith('terminal open setup-install')));
    },
  );

  testWidgets('an earlier version shows the reference and opens no thread', (
    tester,
  ) async {
    final kit = _Kit(tester);
    kit.on('thread-1', title: 'Fix login');
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    kit.host.calls.clear();
    await showAlone(
      tester,
      Material(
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
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('Fix login'), findsOneWidget);
    expect(tiles, findsNothing);
    expect(kit.host.calls, isEmpty);
  });

  testWidgets('threads with one id on two agent hosts keep their own drafts', (
    tester,
  ) async {
    final kit = _Kit(tester)..on('thread-1');
    final studio = FakeAgentHost()
      ..environment = 'studio'
      ..threadList = [threadOf('thread-1', title: 'Fix login')];
    await kit.show([
      conversationAt('thread-1', 'Fix login'),
      conversationAt(
        'thread-1',
        'Fix login',
        address: 'studio.local',
        environment: 'studio',
      ),
    ]);
    await kit.session.addHost('studio.local', studio);
    await tester.pumpAndSettle();
    await writeIn(tester, composerIn(tiles.first), 'Why?');
    await tester.pump();
    expect(textIn(tester, composerIn(tiles.last)).controller.text, isEmpty);
  });

  void report(_Kit kit, int accounts) => kit.host.limitsList = [
    for (var at = 0; at < accounts; at++)
      limitsOf(
        instance: at == 0 ? 'claude' : 'claude-$at',
        windows: const [
          UsageWindow(
            id: 'five_hour',
            kind: 'session',
            usedPercent: 75,
            label: 'Session',
            remainingPercent: 25,
          ),
          UsageWindow(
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
    await tester.sendKeyEvent(.enter);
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
    await letArrive(tester, gate);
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
      kind: .mouse,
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
    await chord(tester, .meta, .keyF);
    expectOne(find.byType(DocumentFind));
    expectNone(inside(tiles, find.byType(DocumentFind)));
    await key(tester, .escape);
    expectNone(find.byType(DocumentFind));

    await tap(tester, composerIn(tiles.first));
    await chord(tester, .meta, .keyF);
    expectOne(find.byType(DocumentFind));
    expectOne(inside(tiles.first, find.byType(DocumentFind)));
    await tester.enterText(keyed('document find field'), 'line');
    await tester.pumpAndSettle();
    expectOne(find.text('1/2'));
    expect(kit.workspace.open.value?.page, kit.page);

    await key(tester, .escape);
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
            item(12, .assistantMessage, ended: true, messageId: 'msg-12'),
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
    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(
      location: tester.getCenter(
        inside(first, find.text('Use the cache.', findRichText: true)),
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, inside(first, find.byTooltip('Reply to this response')));
    expect(find.text('Replying to'), findsNWidgets(2));
    expect((typingIn(first), typingIn(tiles.last)), (true, false));

    await writeIn(tester, composerIn(first), 'Why?');
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    final sent = login.calls.where((call) => call.startsWith('send '));
    expect(sent.single, allOf(contains('msg-12'), endsWith('Why?')));
    expectNone(find.text('Replying to'));

    await writeIn(tester, composerIn(tiles.last), 'And then?');
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(login.calls, contains('send And then?'));

    await writeIn(tester, composerIn(first), 'Once');
    await tester.pump();
    expect(textIn(tester, composerIn(tiles.last)).controller.text, 'Once');
  });

  testWidgets('deleting a thread clears its draft even with a Block open', (
    tester,
  ) async {
    final kit = _Kit(tester)..on('thread-1');
    await kit.show([conversationAt('thread-1', 'Fix login')]);
    await writeIn(tester, composerIn(tiles), 'Half a thought');
    final listed = kit.session.listedThread('thread-1', kit.host)!;
    await kit.session.delete(listed, worktree: false);
    await tester.pumpAndSettle();
    expect(kit.session.composerDrafts.unsent, isEmpty);
    await kit.session.openListed(listed, inMain: true);
    await tester.pumpAndSettle();
    expect(kit.session.composerDrafts.composer.text, isEmpty);
    expect(kit.session.composerDrafts.unsent, isEmpty);
  });

  testWidgets('undoing removal of a conversation Block restores its draft', (
    tester,
  ) async {
    final kit = _Kit(tester);
    await kit.show([null]);
    await writeIn(tester, composerIn(tiles), 'Half a thought');
    final views = kit.workspace.currentPage.value!;
    await views.removeBlock(views.at(0)!);
    await tester.pumpAndSettle();
    expect(
      kit.session.composerDrafts.unsent.values.single.text,
      'Half a thought',
    );
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expect(textIn(tester, composerIn(tiles)).controller.text, 'Half a thought');
  });

  testWidgets('unsent text outlives leaving and ⌘⏎ stays on the Page', (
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
    await writeIn(tester, composerIn(tiles), 'Ship it');
    await chord(tester, .metaLeft, .enter);
    expect(kit.workspace.open.value?.page, kit.page);
  });

  testWidgets('unsent text of a new conversation stays with its Block when '
      'the window is rebuilt', (tester) async {
    final kit = _Kit(tester);
    await kit.show([null, null]);
    await writeIn(tester, composerIn(tiles.first), 'Half a thought');
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
    await showAlone(
      tester,
      AgentShell(state: kit.session, workspace: kit.workspace),
    );
    await tester.pumpAndSettle();
    String textOf(Finder tile) =>
        textIn(tester, composerIn(tile)).controller.text;
    expect(textOf(tiles.first), 'Half a thought');
    expect(textOf(tiles.last), isEmpty);
  });

  testWidgets('a conversation called unlinked opens once its host is added', (
    tester,
  ) async {
    final kit = _Kit(tester)..on('thread-1', messages: 1);
    await kit.show([
      conversationAt('thread-1', 'Fix login', address: 'mini.local'),
    ], connected: false);
    await tester.pump(hostGrace);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Agent hosts'));
    final settings = tester.widget<SettingsPage>(find.byType(SettingsPage));
    expect(settings.section, SettingsSection.agentHosts);
    settings.onClose();
    await tester.pumpAndSettle();
    await kit.session.addHost('mini.local', kit.host);
    await tester.pumpAndSettle();
    expect(find.text('Line 0 of thread-1'), findsOneWidget);
  });
}

Future<(_Kit, FakeSession)> loginOn(WidgetTester tester) async {
  final kit = _Kit(tester);
  final login = kit.on('thread-1', title: 'Fix login', messages: 1);
  await kit.show([conversationAt('thread-1', 'Fix login')]);
  return (kit, login);
}
