import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/status_bar.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit();

  testWidgets('the window is chrome and the content sits on an inset card', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final card = find.byKey(const Key('content card'));
    expect(tester.widget<Material>(card).color, WsPalette.light.card);
    final rect = tester.getRect(card);
    expect(rect.top, WsMetrics.rowHeader);
    expect(rect.right, 1400 - WsMetrics.space3);
    expect(rect.bottom, 900 - WsMetrics.space3);
    expect(
      tester.widget<Material>(find.byKey(const Key('window'))).color,
      WsPalette.light.chrome,
    );
  });

  testWidgets('the sidebar toggle and ⌃⌘S hide and show the sidebar while '
      'the toggle keeps its place', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final card = find.byKey(const Key('content card'));
    final shown = tester.getRect(card).left;
    final toggle = tester.getRect(find.byTooltip('Hide sidebar'));
    expect(find.text('Tables'), findsOneWidget);

    await tester.tap(find.byTooltip('Hide sidebar'));
    await tester.pumpAndSettle();
    expect(find.text('Tables'), findsNothing);
    expect(tester.getRect(find.byTooltip('Show sidebar')), toggle);
    expect(tester.getRect(card).left, shown - WsMetrics.widthSide);

    FocusManager.instance.primaryFocus?.unfocus();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyS);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(find.text('Tables'), findsOneWidget);
    expect(tester.getRect(find.byTooltip('Hide sidebar')), toggle);
  });

  testWidgets('the top row moves the window and a double click zooms it', (
    tester,
  ) async {
    const channel = MethodChannel('liquid/window');
    final calls = <String>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call.method);
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    await kit.show(tester, const [TextPart('Hello')]);
    final row = Offset(900, WsMetrics.rowHeader / 2);

    await tester.dragFrom(row, const Offset(120, 40));
    await tester.pumpAndSettle();
    expect(calls, ['drag']);

    await tester.tapAt(row);
    await tester.pump(const Duration(milliseconds: 50));
    await tester.tapAt(row);
    await tester.pumpAndSettle();
    expect(calls, ['drag', 'doubleClick']);
  });

  testWidgets('the status bar notices open on a glass panel that lists them, '
      'and Clear all empties it', (tester) async {
    final state = SessionState(null);
    await kit.show(tester, const [TextPart('Hello')], session: state);
    state.notify(NoticeLevel.warning, 'Rate limit reached');
    await tester.pump();
    await tester.tap(find.text('Rate limit reached'));
    await tester.pumpAndSettle();
    final list = find.ancestor(
      of: find.text('Notifications'),
      matching: find.byType(FloatingPanel),
    );
    expect(list, findsOneWidget);
    expect(
      find.descendant(of: list, matching: find.text('Rate limit reached')),
      findsOneWidget,
    );

    await tester.tap(find.text('Clear all'));
    await tester.pumpAndSettle();
    expect(state.notices.value, isEmpty);
    expect(find.text('Notifications'), findsNothing);
    await tester.pump(noticeFade);
  });

  testWidgets('the entry in the top row opens the Command Center and shows '
      'its key', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final entry = find.bySemanticsLabel('Search, run or ask');
    expect(
      tester.getRect(entry),
      const Rect.fromLTWH(
        76,
        WsMetrics.space3,
        WsMetrics.widthCommandEntry,
        WsMetrics.heightCommandEntry,
      ),
    );
    expect(
      find.descendant(
        of: find.byKey(const Key('command center entry')),
        matching: find.text('⌘K'),
      ),
      findsOneWidget,
    );
    expect(find.text('Search or run a command'), findsNothing);

    await tester.tap(entry);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('command center')), findsOneWidget);
  });
}
