import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/agent/terminal_panel.dart';
import 'package:liquid/src/links/thread_link.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/projects.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_page.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'chat_kit.dart';
import 'core_kit.dart';
import 'fake_backend.dart' hide agentOf;
import 'focus_kit.dart' hide key;
import 'subagents_panel_test.dart' show agentOf;

const _control = LogicalKeyboardKey.controlLeft;
const _keyR = LogicalKeyboardKey.keyR;

ShortcutSettings _bound(Map<Command, Keys> keys) {
  var settings = ShortcutSettings.standard();
  for (final MapEntry(key: command, value: keys) in keys.entries) {
    settings = settings.change(command, keys);
  }
  return settings;
}

void main() {
  readPlainMarkdown();
  final threads = [
    threadOf('thread-1', title: 'Fix login', updatedMs: 1),
    threadOf('thread-2', title: 'Add tests', updatedMs: 2),
    threadOf('thread-3', title: 'Write docs', updatedMs: 3),
  ];

  Finder list() => find.byKey(const Key('recent threads'));

  Future<ChatBench> showThreads(WidgetTester tester, Keys keys) async {
    final chat = await showChat(
      tester,
      threads: threads,
      shortcuts: _bound({.nextRecentThread: keys}),
    );
    await chat.open('thread-3');
    await chat.open('thread-1');
    return chat;
  }

  testWidgets('a tap of a ⌃ key opens the last thread, a hold lists the recent '
      'ones to step through, and letting go opens the chosen one', (
    tester,
  ) async {
    final chat = await showThreads(tester, const Keys(_keyR, control: true));
    String shown() => chat.state.thread.key.thread;

    await tester.sendKeyDownEvent(_control);
    await tester.sendKeyEvent(_keyR);
    await tester.sendKeyUpEvent(_control);
    await tester.pumpAndSettle();
    expect(shown(), 'thread-3');

    await tester.sendKeyDownEvent(_control);
    await tester.sendKeyEvent(_keyR);
    await tester.pump(const Duration(milliseconds: 100));
    expectNone(list());
    await tester.pump(const Duration(milliseconds: 150));
    expectOne(list());
    expectOne(inside(list(), find.textContaining('Release to open')));
    expectOne(inside(list(), find.text('Current')));
    await tester.sendKeyEvent(.tab);
    await tester.sendKeyUpEvent(_control);
    await tester.pumpAndSettle();
    expectNone(list());
    expect(shown(), 'thread-2', reason: 'never opened, so it follows by use');

    await tester.sendKeyDownEvent(_control);
    await tester.sendKeyEvent(_keyR);
    await tester.pump(const Duration(milliseconds: 250));
    await tester.sendKeyEvent(.escape);
    await tester.sendKeyUpEvent(_control);
    await tester.pumpAndSettle();
    expectNone(list());
    expect(shown(), 'thread-2');
  });

  testWidgets('any other key for the recent threads switches at once', (
    tester,
  ) async {
    final chat = await showThreads(
      tester,
      const Keys(_keyR, meta: true, alt: true),
    );
    await chat.press(_keyR, option: true);
    expectNone(list());
    expect(chat.state.thread.key.thread, 'thread-3');
  });

  testWidgets('the turn keys step through the prompts and end at the newest '
      'text', (tester) async {
    const up = Keys(.arrowUp, control: true);
    const down = Keys(.arrowDown, control: true);
    await showChat(
      tester,
      transcript: [
        for (var turn = 1; turn <= 12; turn++) ...[
          userMessage(turn, 'Prompt $turn'),
          reply(turn, List.filled(40, 'A line of the answer.').join('\n\n')),
        ],
      ],
      turns: [for (var turn = 1; turn <= 12; turn++) turnOf(turn)],
      shortcuts: _bound({.previousTurn: up, .nextTurn: down}),
    );
    final view = tester.getRect(find.byType(ChatView));
    void expectShown(String prompt) {
      final found = find.text(prompt);
      expect(found, findsOneWidget);
      expect(view.contains(tester.getCenter(found)), isTrue, reason: prompt);
    }

    Future<void> step(Keys keys) => chord(tester, _control, keys.key);
    await step(up);
    expectShown('Prompt 12');
    await step(up);
    await step(up);
    expectShown('Prompt 10');
    await step(down);
    expectShown('Prompt 11');
    await step(down);
    await step(down);
    final list = tester.state<ScrollableState>(
      inside(find.byType(ChatView), find.byType(Scrollable)).first,
    );
    expect(list.position.pixels, 0);
  });

  testWidgets('F6 moves the focus from area to area and finds the control that '
      'had it', (tester) async {
    final chat = await showChat(tester, threads: threads);
    await chat.openPanel('Terminal');
    final terminal = FocusManager.instance.primaryFocus!;
    bool within<T extends Widget>() =>
        FocusManager.instance.primaryFocus!.context!
            .findAncestorWidgetOfExactType<T>() !=
        null;
    expect(within<TerminalPanel>(), isTrue);
    await key(tester, .f6);
    expect(within<Sidebar>(), isTrue);
    await chord(tester, .shiftLeft, .f6);
    expect(FocusManager.instance.primaryFocus, terminal);
    for (var press = 0; press < 5 && !chat.composerFocused; press++) {
      await chord(tester, .shiftLeft, .f6);
    }
    expect(chat.composerFocused, isTrue);
  });

  testWidgets('F6 leaves a panel surface that has the focus itself', (
    tester,
  ) async {
    final chat = await showChat(tester, threads: threads);
    await chat.openPanel('Files');
    await key(tester, .f6);
    final focused = FocusManager.instance.primaryFocus!.context!;
    expect(focused.findAncestorWidgetOfExactType<Sidebar>(), isNotNull);
  });

  testWidgets('⌘O opens the folder of the thread in the chosen editor, or the '
      'file the panel shows', (tester) async {
    final chat = await showChat(
      tester,
      prepare: (host) => host.session.editorList = ['zed', 'cursor'],
    );
    await chat.press(.keyO);
    expect(chat.session.calls, contains('open in editor zed'));
    chat.session.files['lib/main.dart'] = 'main';
    await chat.openPanel('Files');
    await tap(tester, find.text('lib'));
    await tap(tester, find.text('main.dart'));
    await chat.press(.keyO);
    expect(chat.session.calls, contains('open path lib/main.dart zed'));
  });

  testWidgets('the read key marks a finished thread read', (tester) async {
    final chat = await showChat(
      tester,
      threads: [
        threadOf(
          'thread-1',
          state: .completed,
          placement: placementOf(completedRun: true),
        ),
      ],
      shortcuts: _bound({.toggleRead: const Keys(_keyR, control: true)}),
    );
    final visits = chat.session.visits;
    await chord(tester, _control, _keyR);
    expect(chat.session.visits, visits + 1);
  });

  group('the Command Center', () {
    final kit = CoreKit();
    late FakeAgentHost host;
    late SessionState state;

    Future<void> show(
      WidgetTester tester, {
      List<SubagentRow> subagents = const [],
    }) async {
      await tester.pumpWidget(const SizedBox());
      host = FakeAgentHost()..threadList = threads;
      host.session.family = lineageOf(subagents: subagents);
      state = SessionState(host);
      addTearDown(state.dispose);
      await tester.pump();
      await state.projects.add(acmeRoot);
      state.chooseStartRoot(acmeRoot);
      await state.loadStart();
      await state.openThread('thread-1', root: acmeRoot);
      await kit.show(tester, const [], session: state);
    }

    Future<void> run(WidgetTester tester, String action) async {
      await chord(tester, .metaLeft, .keyK);
      final center = find.byKey(const Key('command center'));
      await typeInto(
        tester,
        inside(center, find.byType(TextField)),
        '>$action',
      );
      await tap(tester, inside(center, find.text(action)));
    }

    testWidgets('starts a thread in a project or without one', (tester) async {
      await show(tester);
      final link = await copied(tester, () => run(tester, 'Copy thread'));
      expect(parseThreadLink(link!)?.thread, 'thread-1');
      await run(tester, 'Restart agent session');
      expect(host.session.calls, contains('restart session'));
      await run(tester, 'New thread in ${projectName(acmeRoot)}');
      expect(state.thread.draft, isTrue);
      expect(state.startRoot.value, acmeRoot);
      await run(tester, 'New thread without a project');
      expect(state.startRoot.value, isNull);
    });

    testWidgets('adds a project and starts a thread in it', (tester) async {
      final pickFolder = SourcePlatform.pickFolder;
      addTearDown(() => SourcePlatform.pickFolder = pickFolder);
      SourcePlatform.pickFolder = () async => '/work/docs';
      await show(tester);
      await run(tester, 'Add project');
      expect(state.projects.roots.value, contains('/work/docs'));
      expect(state.startRoot.value, '/work/docs');
    });

    testWidgets('shows the subagents only in a thread that has some', (
      tester,
    ) async {
      await show(tester);
      await run(tester, 'Show subagents');
      expectNone(find.byKey(const Key('right panel')));
      await show(tester, subagents: [agentOf('Scout')]);
      await run(tester, 'Show subagents');
      expectOne(find.byKey(const Key('right panel')));
    });

    testWidgets('goes to a file and to the theme', (tester) async {
      await show(tester);
      await run(tester, 'Go to file');
      expectOne(find.byKey(const Key('file picker')));
      await key(tester, .escape);
      await run(tester, 'Change theme');
      expectOne(find.byType(SettingsPage));
    });
  });
}
