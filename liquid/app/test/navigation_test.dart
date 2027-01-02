import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/agent/terminal_panel.dart';
import 'package:liquid/src/links/thread_link.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/projects.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'chat_kit.dart';
import 'core_kit.dart';
import 'fake_backend.dart' hide agentOf;
import 'focus_kit.dart' hide key;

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

  testWidgets('next thread skips other addresses of the same thread', (
    tester,
  ) async {
    final chat = await showChat(
      tester,
      threads: threads,
      shortcuts: _bound({.nextThread: const Keys(_keyR, control: true)}),
    );
    await chat.state.addHost(
      'again',
      FakeAgentHost()
        ..environment = chat.host.environment
        ..threadList = threads,
    );
    await tester.pumpAndSettle();
    await chord(tester, _control, _keyR);
    await tester.pumpAndSettle();
    expect(chat.state.thread.key.thread, 'thread-2');
  });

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
    await tapTexts(tester, ['lib', 'main.dart']);
    await chat.press(.keyO);
    expect(chat.session.calls, contains('open path lib/main.dart zed'));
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
  });
}
