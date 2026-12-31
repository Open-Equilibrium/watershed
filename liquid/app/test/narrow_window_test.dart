import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/rail.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'capabilities_kit.dart';
import 'chat_kit.dart';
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
    await tap(tester, chat.composer);

    await tap(tester, find.byTooltip('Show sidebar'));
    expectOne(_sidebar);
    expect(tester.getRect(_card), card);
    expect(chat.composerFocused, isFalse);
    expect(find.semantics.byLabel('Attach files or a folder'), findsNothing);

    await key(tester, .escape);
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
  });
}
