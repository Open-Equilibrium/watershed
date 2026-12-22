import 'dart:async';
import 'dart:ui' show AppExitResponse;

import 'package:flterm/flterm.dart' show TerminalView;
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/files_panel.dart';
import 'package:liquid/src/agent/tabs/sliding_tabs.dart';
import 'package:liquid/src/diff/diff_view.dart';
import 'package:liquid/src/rust/api/terminal.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _panel = find.byKey(const Key('right panel'));
final _launcher = find.text('Open a surface');

void main() {
  setUp(readPlainMarkdown);

  List<String> tabs(WidgetTester tester) {
    final strip = tester.widget<SlidingTabs<String>>(
      find.descendant(of: _panel, matching: find.byType(SlidingTabs<String>)),
    );
    return [
      for (final id in strip.all)
        id == strip.selected
            ? '[${strip.look(id).title}]'
            : strip.look(id).title,
    ];
  }

  Future<void> menuOf(WidgetTester tester, Finder tab, String entry) async {
    await tap(tester, tab, buttons: kSecondaryButton);
    await tap(tester, find.text(entry));
  }

  testWidgets('⌘⌥B opens the launcher, whose letters and arrows open a '
      'surface, and hides and shows the panel with its tabs', (tester) async {
    final chat = await showChat(tester);
    await chat.togglePanel();
    expectOne(_launcher);
    await key(tester, LogicalKeyboardKey.keyF);
    expect(tabs(tester), ['[Files]']);
    expectOne(find.byType(FilesPanel));

    await chat.togglePanel();
    expectNone(_panel);
    expect(chat.composerFocused, isTrue);
    await tap(tester, find.byTooltip('Toggle right panel'));
    expect(tabs(tester), ['[Files]']);

    await tap(tester, find.bySemanticsLabel('Close Files'));
    expectNone(_panel);
    await chat.togglePanel();
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.enter);
    expect(tabs(tester), ['[Terminal 1]']);
  });

  testWidgets('the panel holds several terminals and browsers beside one Diff, '
      'and its tab menu closes others, those to the right and all', (
    tester,
  ) async {
    final chat = await showChat(tester);
    for (final label in ['Browser', 'Diff', 'Files', 'Diff', 'Browser']) {
      await chat.openPanel(label);
    }
    expect(tabs(tester), ['Browser', 'Diff', 'Files', '[Browser]']);
    await menuOf(tester, chat.tab('Diff'), 'Close to the right');
    expect(tabs(tester), ['Browser', '[Diff]']);
    await menuOf(tester, chat.tab('Browser'), 'Duplicate');
    expect(tabs(tester), ['Browser', 'Diff', '[Browser]']);
    await menuOf(tester, chat.tab('Diff'), 'Close others');
    expect(tabs(tester), ['[Diff]']);
    await chat.openPanel('Files');
    await menuOf(tester, chat.tab('Files'), 'Close all');
    expectNone(_panel);
  });

  testWidgets('Shift-click picks a run of tabs that ⌘W closes together', (
    tester,
  ) async {
    final chat = await showChat(tester);
    for (final label in ['Browser', 'Diff', 'Files']) {
      await chat.openPanel(label);
    }
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tap(tester, chat.tab('Diff'));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await chat.press(LogicalKeyboardKey.keyW);
    expect(tabs(tester), ['[Browser]']);
  });

  testWidgets('dragging one of several picked tabs moves them all, and '
      'dragging another one lets go of them', (tester) async {
    final chat = await showChat(tester);
    for (final label in ['Browser', 'Diff', 'Files', 'Linked items']) {
      await chat.openPanel(label);
    }
    await tap(tester, chat.tab('Diff'));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tap(tester, chat.tab('Browser'));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);

    Future<void> drag(String tab, String onto) async {
      final from = tester.getCenter(chat.tab(tab));
      final by = tester.getCenter(chat.tab(onto)) - from;
      await tester.timedDragFrom(from, by, const Duration(milliseconds: 200));
      await tester.pumpAndSettle();
    }

    await drag('Diff', 'Linked items');
    expect(tabs(tester), ['Files', 'Linked items', 'Browser', '[Diff]']);
    await drag('Files', 'Linked items');
    expect(tabs(tester), ['Linked items', '[Files]', 'Browser', 'Diff']);
    await chat.press(LogicalKeyboardKey.keyW);
    expect(tabs(tester), hasLength(3));
  });

  testWidgets('⌘W in a terminal asks before it ends the shell, and with the '
      'focus in the chat leaves the panel alone', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Diff');
    await chat.openPanel('Terminal');
    final terminal = tester.widget<TerminalView>(find.byType(TerminalView));
    expect(terminal.focusNode!.hasFocus, isTrue);

    await chat.press(LogicalKeyboardKey.keyW);
    expectOne(find.text('Close terminal "Terminal 1"?'));
    await tap(tester, find.text('Cancel'));
    expectOne(find.byType(TerminalView));
    expect(chat.session.calls, isNot(contains('terminal close term-1')));

    await chat.press(LogicalKeyboardKey.keyW);
    await tap(tester, find.text('Close terminal'));
    expect(chat.session.calls, contains('terminal close term-1'));
    expect(tabs(tester), ['[Diff]']);
    await tap(tester, chat.composer);
    await chat.press(LogicalKeyboardKey.keyW);
    expectNone(find.byType(ChatView));
  });

  testWidgets('with the confirmation off a terminal closes at once', (
    tester,
  ) async {
    final chat = await showChat(
      tester,
      chat: ChatSettingsController(
        const ChatSettings(confirmTerminalClose: false),
      ),
    );
    await chat.openPanel('Terminal');
    await tap(tester, find.byTooltip('Close Terminal'));
    expect(chat.session.calls, contains('terminal close term-1'));
    expectNone(find.byType(TerminalView));
  });

  testWidgets('⌘ keys reach Liquid from a program that reads every key', (
    tester,
  ) async {
    final chat = await showChat(tester);
    await chat.openPanel('Terminal');
    chat.session.emitTerminal(
      'term-1',
      const BridgeTerminalEvent(
        kind: BridgeTerminalKind.output,
        text: '\x1b[>1u',
        status: '',
        hasRunningSubprocess: true,
      ),
    );
    await tester.pumpAndSettle();
    await chat.press(LogicalKeyboardKey.keyW);
    expectOne(find.text('Close terminal "Terminal 1"?'));
    expect(chat.session.calls, isNot(contains(startsWith('terminal write'))));
  });

  testWidgets('a terminal of a thread that is not connected stays, and the '
      'reason is told', (tester) async {
    final chat = await showTwoThreads(tester);
    await chat.openPanel('Terminal');
    await chat.pick('Add tests', FakeSession(id: 'thread-2'));
    final connects = chat.host.hold = Completer<void>();
    final back = FakeSession();
    await chat.pick('Fix login', back);
    expect(tabs(tester), ['[Terminal 1]']);

    await menuOf(tester, chat.tab('Terminal 1'), 'Close');
    expectNone(find.text('Close terminal "Terminal 1"?'));
    expectOne(find.textContaining('is not connected'));
    expect(tabs(tester), ['[Terminal 1]']);

    connects.complete();
    await tester.pumpAndSettle();
    await menuOf(tester, chat.tab('Terminal 1'), 'Close');
    await tap(tester, find.text('Close terminal'));
    expect(back.calls, contains('terminal close term-1'));
    expectNone(_panel);
  });

  for (final fails in [false, true]) {
    testWidgets('an edit typed just before a thread switch '
        '${fails ? 'that cannot be written is told and kept' : 'is written'}', (
      tester,
    ) async {
      final chat = await showTwoThreads(tester);
      final first = chat.session..files['a.dart'] = 'a\n';
      if (fails) first.writeError = StateError('disk full');
      await chat.openPanel('Files');
      await tap(tester, find.text('a.dart'));
      final editor = find.byKey(const Key('file editor'));
      await tester.enterText(editor, 'mine\n');
      final writes = first.gates['write'] = Completer<void>();
      await chat.pick('Add tests', FakeSession(id: 'thread-2'));
      expect(first.calls, contains('write file a.dart'));
      expect(first.closed, isFalse);
      writes.complete();
      await tester.pumpAndSettle();
      expect(first.closed, isTrue);
      expect(first.files['a.dart'], fails ? 'a\n' : 'mine\n');
      final told = find.textContaining('Could not save a.dart');
      fails ? expectOne(told) : expectNone(told);

      final again = FakeSession()..files.addAll(first.files);
      await chat.pick('Fix login', again);
      expect(tester.widget<TextField>(editor).controller!.text, 'mine\n');
      await tester.pump(const Duration(milliseconds: 600));
      await tester.pumpAndSettle();
      expect(again.files['a.dart'], 'mine\n');
    });
  }

  testWidgets('an edit typed just before Liquid quits is written before the '
      'app ends', (tester) async {
    final chat = await showChat(tester);
    final session = chat.session..files['a.dart'] = 'a\n';
    await chat.openPanel('Files');
    await tap(tester, find.text('a.dart'));
    await tester.enterText(find.byKey(const Key('file editor')), 'mine\n');
    final writes = session.gates['write'] = Completer<void>();
    AppExitResponse? answer;
    unawaited(
      tester.binding.handleRequestAppExit().then((given) => answer = given),
    );
    await tester.pump(const Duration(milliseconds: 100));
    expect(session.calls, contains('write file a.dart'));
    expect(answer, isNull);
    expect(session.closed, isFalse);
    writes.complete();
    await tester.pumpAndSettle();
    expect(answer, AppExitResponse.exit);
    expect(session.files['a.dart'], 'mine\n');
  });

  for (final hangs in [false, true]) {
    testWidgets('a write that ${hangs ? 'does not end' : 'fails'} keeps Liquid '
        'open once and says so, and quitting again leaves', (tester) async {
      final chat = await showChat(tester);
      final session = chat.session..files['a.dart'] = 'a\n';
      await chat.openPanel('Files');
      await tap(tester, find.text('a.dart'));
      final editor = find.byKey(const Key('file editor'));
      await tester.enterText(editor, 'mine\n');
      if (hangs) {
        session.gates['write'] = Completer<void>();
      } else {
        session.writeError = StateError('disk full');
      }
      Future<AppExitResponse?> quit() async {
        AppExitResponse? answer;
        unawaited(
          tester.binding.handleRequestAppExit().then((given) => answer = given),
        );
        await tester.pump();
        await tester.pump(const Duration(seconds: 4));
        await tester.pump();
        return answer;
      }

      expect(await quit(), AppExitResponse.cancel);
      expectOne(
        find.textContaining('a.dart is not saved. Quit again to leave'),
      );
      expect(tester.widget<TextField>(editor).controller!.text, 'mine\n');
      expect(session.closed, isFalse);
      expect(await quit(), AppExitResponse.exit);
    });
  }

  testWidgets('each edit lost to a change on disk keeps Liquid open once', (
    tester,
  ) async {
    final chat = await showChat(tester);
    final session = chat.session..files['a.dart'] = 'a\n';
    await chat.openPanel('Files');
    await tap(tester, find.text('a.dart'));
    final editor = find.byKey(const Key('file editor'));
    Future<AppExitResponse> quit() async {
      final answer = tester.binding.handleRequestAppExit();
      await tester.pump(const Duration(milliseconds: 100));
      await tester.pumpAndSettle();
      return answer;
    }

    for (final theirs in ['one\n', 'two\n']) {
      await tester.enterText(editor, 'mine\n');
      session.files['a.dart'] = theirs;
      expect(await quit(), AppExitResponse.cancel);
      expectOne(find.textContaining('a.dart is not saved'));
      expect(tester.widget<TextField>(editor).controller!.text, theirs);
    }
    expect(await quit(), AppExitResponse.exit);
  });

  testWidgets('a hidden panel detaches its terminal and attaches it again '
      'without ending the shell, whose exit closes the tab', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Terminal');
    await chat.togglePanel();
    expect(chat.session.calls, contains('terminal stop term-1'));
    expect(chat.session.calls, isNot(contains('terminal close term-1')));
    await chat.togglePanel();
    expectOne(find.byType(TerminalView));
    chat.session.emitTerminal(
      'term-1',
      const BridgeTerminalEvent(
        kind: BridgeTerminalKind.exited,
        text: '',
        status: '',
        hasRunningSubprocess: false,
      ),
    );
    await tester.pumpAndSettle();
    expectNone(_panel);
  });

  testWidgets('⌘D shows Diff, brings it to the front and then hides the '
      'panel', (tester) async {
    final chat = await showChat(tester);
    await chat.press(LogicalKeyboardKey.keyD);
    await chat.openPanel('Files');
    expectNone(find.byType(DiffView));
    await chat.press(LogicalKeyboardKey.keyD);
    expect(tabs(tester), ['[Diff]', 'Files']);
    await chat.press(LogicalKeyboardKey.keyD);
    expectNone(_panel);
  });

  testWidgets('⌘⌥E opens a closed panel over the whole thread and gives the '
      'chat its place back, with its draft', (tester) async {
    final chat = await showChat(tester);
    await chat.type('Half a thought');
    final whole = tester.getSize(chat.header).width;
    await chat.press(LogicalKeyboardKey.keyE, option: true);
    expect(tester.getSize(_panel).width, whole);
    expectOne(_launcher);
    await key(tester, LogicalKeyboardKey.keyF);
    expect(tester.getSize(_panel).width, whole);
    await tap(tester, find.byTooltip('Restore panel size'));
    expect(tester.getSize(_panel).width, lessThan(whole));
    expect(chat.draft.text, 'Half a thought');

    await tap(tester, find.byTooltip('Maximize panel'));
    await chat.togglePanel();
    await chat.togglePanel();
    expect(tester.getSize(_panel).width, lessThan(whole));
  });

  testWidgets('leaving a maximized panel gives the composer the focus', (
    tester,
  ) async {
    final chat = await showChat(
      tester,
      prepare: (host) => host.session.files['a.dart'] = 'a',
    );
    Future<void> maximize(String surface) async {
      await chat.openPanel(surface);
      await tap(tester, find.byTooltip('Maximize panel'));
      expect(chat.composerFocused, isFalse);
    }

    await maximize('Files');
    await chat.togglePanel();
    expect(chat.composerFocused, isTrue, reason: 'hidden');

    await maximize('Files');
    await menuOf(tester, find.text('a.dart'), 'Add to chat');
    expect(chat.composerFocused, isTrue, reason: 'added to the chat');
    expect(chat.draft.text, contains('a.dart'));
    expectOne(find.byTooltip('Maximize panel'));

    await maximize('Files');
    await chat.press(LogicalKeyboardKey.keyL);
    expect(chat.composerFocused, isTrue, reason: 'asked for');

    await maximize('Files');
    await chat.press(LogicalKeyboardKey.keyW);
    expectNone(_panel);
    expect(chat.composerFocused, isTrue, reason: 'closed');
  });

  testWidgets('in a terminal ⌘D and ⌘⇧D split it, up to four, and ⌘N opens '
      'another tab', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Terminal');
    List<Rect> panes() => [
      for (final pane in find.byType(TerminalView).evaluate())
        tester.getRect(find.byWidget(pane.widget)),
    ];
    await chat.press(LogicalKeyboardKey.keyD);
    expectOne(find.text('Side by side'));
    expect(panes(), hasLength(2));
    expect(panes().last.left, greaterThanOrEqualTo(panes().first.right));
    expect(tabs(tester), ['[Terminal 2]']);

    await chat.press(LogicalKeyboardKey.keyD, shift: true);
    expectOne(find.text('Stacked'));
    expect(panes().last.top, greaterThanOrEqualTo(panes().first.bottom));

    await chat.press(LogicalKeyboardKey.keyD);
    await chat.press(LogicalKeyboardKey.keyD);
    expect(panes(), hasLength(4));
    expect(
      find.byTooltip('Split Terminal Vertically (max 4 per group)'),
      findsOneWidget,
    );

    await tap(tester, find.byTooltip('Close Terminal 2'));
    await tap(tester, find.text('Close terminal'));
    expect(panes(), hasLength(3));

    await chat.press(LogicalKeyboardKey.keyN);
    expect(tabs(tester), ['Terminal 4', '[Terminal 2]']);
    expect(chat.session.calls, isNot(contains('terminal close term-1')));
  });

  testWidgets('Find in terminal starts at the newest match and gives the '
      'terminal its focus back', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Terminal');
    chat.session.emitTerminal(
      'term-1',
      const BridgeTerminalEvent(
        kind: BridgeTerminalKind.output,
        text: 'error one\r\nfine\r\nerror two\r\n',
        status: '',
        hasRunningSubprocess: false,
      ),
    );
    await tester.pumpAndSettle();
    await chat.press(LogicalKeyboardKey.keyF);
    final field = find.byKey(const Key('document find field'));
    expect(
      tester.widget<TextField>(field).decoration!.hintText,
      'Find in terminal',
    );
    await tester.enterText(field, 'ERROR');
    await tester.pumpAndSettle();
    expectOne(find.text('2/2'));
    await tap(tester, find.byTooltip('Previous match'));
    expectOne(find.text('1/2'));
    await tap(tester, find.byTooltip('Close find'));
    expectNone(field);
    final terminal = tester.widget<TerminalView>(find.byType(TerminalView));
    expect(terminal.focusNode!.hasFocus, isTrue);
  });

  testWidgets('a Browser tab that plays sound is muted on the tab, and any '
      'from its menu', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Browser');
    await chat.browseTo('localhost:3000');
    final page = chat.engines.single;
    expectNone(find.byTooltip('Mute tab'));
    page.sound(on: true);
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Mute tab'));
    expect(page.mutes, [true]);
    expectOne(find.byTooltip('Unmute tab'));
    page.sound(on: false);
    await tester.pumpAndSettle();
    expectNone(find.byTooltip('Unmute tab'));
    await menuOf(tester, chat.tab('localhost:3000'), 'Unmute tab');
    expect(page.mutes, [true, false]);
  });
}
