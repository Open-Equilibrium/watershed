import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/layout_settings.dart';
import 'package:liquid/src/agent/rail.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show OpenPage;

import 'capabilities_kit.dart';
import 'chat_kit.dart';
import 'core_kit.dart' hide key;
import 'fake_backend.dart';
import 'focus_kit.dart';

const _wide = Size(1400, 900);
const _smallest = Size(400, 360);
const _third = Size(640, 480);

final _card = find.byKey(const Key('content card'));
final _sidebar = find.byKey(const Key('sidebar usage'));
final _panel = find.byKey(const Key('right panel'));

void main() {
  setUp(readPlainMarkdown);

  Future<void> resize(WidgetTester tester, Size size) async {
    await tester.binding.setSurfaceSize(size);
    await tester.pumpAndSettle();
  }

  Future<ChatBench> show(WidgetTester tester, Size size) async {
    final chat = await showTwoThreads(
      tester,
      transcript: [userMessage(1, 'Run it')],
    );
    await tester.pumpWidget(const SizedBox());
    await CapsKit().show(tester, session: chat.state, open: false);
    await tap(tester, find.bySemanticsLabel('Messages').first);
    await tap(tester, find.text('Fix login').first);
    await resize(tester, size);
    return chat;
  }

  testWidgets('in a narrow window the sidebar lies over the content, holds '
      'the focus, and Escape gives it back', (tester) async {
    final chat = await show(tester, _third);
    expectNone(_sidebar);
    final card = tester.getRect(_card);
    expect(card.left, railWidth + WsMetrics.space3);
    await chat.type('draft');

    await tap(tester, find.byTooltip('Show sidebar'));
    expectOne(_sidebar);
    expect(tester.getRect(_card), card);
    expect(chat.composerFocused, isFalse);
    expect(find.semantics.byLabel('Attach files or a folder'), findsNothing);

    await tap(tester, find.byTooltip('Settings'));
    await key(tester, .escape);
    expectNone(find.byKey(const Key('settings')));
    expectOne(_sidebar);
    await key(tester, .escape);
    expect(chat.draft.text, 'draft');
    expectNone(_sidebar);
    expect(chat.composerFocused, isTrue);

    await resize(tester, _wide);
    expectOne(_sidebar);
    expect(tester.getRect(_card).left, card.left + WsMetrics.widthSide);
  });

  testWidgets('a section of the rail opens the sidebar over the content, and '
      'what is opened there, or a click beside it, closes it', (tester) async {
    await show(tester, _third);
    await tap(tester, find.bySemanticsLabel('Messages').first);
    expectOne(_sidebar);
    await tap(tester, find.text('Add tests'));
    expectNone(_sidebar);

    await tap(tester, find.bySemanticsLabel('Library').first);
    expectOne(find.byKey(const Key('sidebar history')));
    await tapAt(tester, tester.getRect(_card).centerRight - const Offset(9, 0));
    expectNone(find.byKey(const Key('sidebar history')));
  });

  testWidgets('where chat and right panel have no room beside each other, the '
      'panel lies over the chat', (tester) async {
    final chat = await show(tester, _wide);
    await chat.openPanel('Files');
    final beside = tester.getSize(find.byType(ChatView)).width;
    await resize(tester, const Size(940, 640));
    expectOne(_panel);
    final card = tester.getRect(_card);
    expect(tester.getSize(find.byType(ChatView)).width, greaterThan(440));
    expect(tester.getRect(_panel).right, card.right);
    expect(tester.getRect(_panel).left, greaterThan(card.left));

    await tapAt(tester, card.centerLeft + const Offset(9, 0));
    expectNone(_panel);
    expect(chat.composerFocused, isTrue);
    await chat.togglePanel();
    await tap(tester, find.byKey(const Key('add panel surface')));
    await key(tester, .escape);
    expectNone(find.byKey(const Key('add Terminal')));
    expectOne(_panel);
    await key(tester, .escape);
    expectNone(_panel);
    expect(chat.composerFocused, isTrue);

    await chat.togglePanel();
    await resize(tester, _wide);
    expect(tester.getSize(find.byType(ChatView)).width, beside);
  });

  testWidgets('nothing is cut in the smallest window', (tester) async {
    final chat = await show(tester, _smallest);
    for (final label in ['Browser', 'Terminal', 'Files', 'Diff']) {
      await chat.openPanel(label);
    }
    await chat.togglePanel();
    for (final section in ['Library', 'Messages', 'Capabilities']) {
      await tap(tester, find.bySemanticsLabel(section).first);
    }
    await key(tester, .escape);
    await tap(tester, find.byTooltip('Settings'));
    await tester.sendKeyDownEvent(.controlLeft);
    await chat.press(.keyS);
    await tester.sendKeyUpEvent(.controlLeft);
    expectNone(find.byType(Sidebar));
  });

  testWidgets(
    'the terminal yields Escape to a sheet and thread search uncovers chat',
    (tester) async {
      final chat = await show(tester, _third);
      await chat.openPanel('Terminal');
      await key(tester, .escape);
      expectNone(_panel);
      expect(chat.composerFocused, isTrue);
      await chat.openPanel('Files');
      await chat.press(.keyF);
      expectNone(_panel);
      expectOne(find.text('Find in thread'));
    },
  );

  testWidgets('a panel cannot be dragged past its minimum', (tester) async {
    final chat = await show(tester, const Size(940, 640));
    await chat.openPanel('Files');
    await tester.drag(
      find.byKey(const Key('panel resize')),
      const Offset(700, 0),
    );
    await tester.pumpAndSettle();
    expect(tester.getSize(_panel).width, 360);
  });

  testWidgets('a sheet never passes file drops to the chat underneath', (
    tester,
  ) async {
    final chat = await show(tester, _third);
    final attach = find.text('Drop files to attach');
    await tap(tester, find.byTooltip('Show sidebar'));
    await dragFilesTo(tester, tester.getCenter(_sidebar));
    expectOne(find.text('Drop folders to add projects'));
    expectNone(attach);
    await nativeDrop(tester, 'exited', null);
    await key(tester, .escape);
    await resize(tester, _wide);
    await chat.openPanel('Files');
    await dragFilesTo(tester, tester.getCenter(find.byType(ChatView)));
    expectOne(attach);
    await resize(tester, _third);
    expectNone(attach);
    await nativeDrop(tester, 'exited', null);
    await dragFilesTo(tester, tester.getCenter(_panel));
    expectNone(attach);
    await nativeDrop(tester, 'exited', null);
  });

  testWidgets('a wide saved sidebar leaves room to dismiss it at the minimum', (
    tester,
  ) async {
    final chat = await showChat(tester);
    final layout = LayoutSettingsController(const LayoutSettings(width: 400));
    await tester.pumpWidget(const SizedBox());
    await pumpApp(
      tester,
      AgentShell(state: chat.state, layout: layout),
      size: _smallest,
    );
    await tap(tester, find.byTooltip('Show sidebar'));
    final sidebar = find.byType(Sidebar);
    expectOne(sidebar);
    expect(
      _smallest.width - tester.getRect(sidebar).right,
      greaterThanOrEqualTo(48),
    );
    await tester.tapAt(const Offset(380, 240));
    await tester.pumpAndSettle();
    expectNone(sidebar);
    await resize(tester, _wide);
    expect(tester.getSize(sidebar).width, 400);
  });

  testWidgets('empty repository lists fit at the minimum window size', (
    tester,
  ) async {
    await showChat(tester, size: _smallest);
    for (final name in ['issues', 'pull requests']) {
      await tap(tester, find.byTooltip('Show sidebar'));
      await tap(tester, find.byKey(Key('sidebar $name')));
      expectOne(find.byKey(const Key('repository list')));
      expectOne(find.text('No $name yet.').hitTestable());
      expectNone(find.byType(Sidebar));
    }
  });

  testWidgets('text that was narrow leaves no gap in a wide window, also when '
      'the Page is opened again', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, [
      TextPart('Yearly contracts keep their price. ' * 8),
      const TextPart('After'),
    ]);
    double top() => tester.getTopLeft(section(1)).dy;
    final before = top();
    await resize(tester, _smallest);
    await resize(tester, _wide);
    expect(top(), before);

    await resize(tester, _smallest);
    await tester.pump(const Duration(seconds: 2));
    final open = kit.workspace.open.value!;
    kit.workspace.open.value = null;
    await resize(tester, _wide);
    kit.workspace.open.value = OpenPage(open.area, open.page);
    await tester.pumpAndSettle();
    expect(top(), before);
  });

  testWidgets('the sidebar leaves the rail clear in RTL', (tester) async {
    final chat = await showChat(tester);
    await pumpApp(
      tester,
      Directionality(
        textDirection: TextDirection.rtl,
        child: AgentShell(state: chat.state),
      ),
      size: _third,
    );
    await tap(tester, find.byTooltip('Show sidebar'));
    expect(
      tester.getRect(find.byType(Sidebar)).right,
      tester.getRect(find.byType(Rail)).left,
    );
  });
}
