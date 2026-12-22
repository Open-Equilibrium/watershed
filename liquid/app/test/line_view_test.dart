import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/editing/line_text.dart';

import 'line_kit.dart';

void main() {
  testWidgets('double and right clicks take the words a text field takes', (
    tester,
  ) async {
    const text = 'foo bar\nשלום, two  three\nend.\n';
    Future<List<TextSelection>> click(Widget field, LineKit kit) async {
      await kit.show(tester, lineApp(field));
      final taken = <TextSelection>[];
      for (var y = 10.0; y < 60; y += 20) {
        for (var x = 2.5; x < 190; x += 5) {
          kit.text.selection = const TextSelection.collapsed(
            offset: text.length,
          );
          await tester.pump(const Duration(seconds: 1));
          final at = Offset(x, y);
          await tester.tapAt(at, kind: PointerDeviceKind.mouse);
          await tester.pump(const Duration(milliseconds: 50));
          await tester.tapAt(at, kind: PointerDeviceKind.mouse);
          await tester.pump();
          taken.add(kit.text.selection);
          kit.text.selection = const TextSelection.collapsed(
            offset: text.length,
          );
          await tester.pump(const Duration(seconds: 1));
          await tester.tapAt(
            at,
            kind: PointerDeviceKind.mouse,
            buttons: kSecondaryButton,
          );
          await tester.pump();
          taken.add(kit.text.selection);
        }
      }
      return taken;
    }

    final native = LineKit(text);
    final expected = await click(
      TextField(
        controller: native.text,
        focusNode: native.focus,
        style: lineStyle,
        cursorWidth: 2,
        maxLines: null,
        decoration: null,
      ),
      native,
    );
    final kit = LineKit(text);
    final found = await click(kit.field(), kit);
    for (var index = 0; index < found.length; index++) {
      expect(
        (found[index].start, found[index].end),
        (expected[index].start, expected[index].end),
        reason: 'click $index',
      );
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  Future<void> drag(WidgetTester tester, Offset from, Offset to) async {
    final mouse = await tester.startGesture(
      from,
      kind: PointerDeviceKind.mouse,
    );
    await tester.pump(const Duration(seconds: 1));
    await mouse.moveTo(from + const Offset(10, 0));
    await mouse.moveTo(to);
    for (var frame = 0; frame < 200; frame++) {
      await tester.pump(const Duration(milliseconds: 20));
    }
    await mouse.up();
    await tester.pumpAndSettle();
  }

  testWidgets('dragging past the sides scrolls long lines along', (
    tester,
  ) async {
    final kit = LineKit('${'word ' * 30}end\nshort');
    await kit.show(tester, lineApp(kit.field(wrap: false)));
    await drag(tester, const Offset(31, 10), const Offset(230, 10));
    expect(
      kit.text.selection,
      const TextSelection(baseOffset: 3, extentOffset: 153),
    );
    final caret = lineField(tester).rectAt(150)!;
    expect(caret.left, inInclusiveRange(0, 200));
    await drag(tester, caret.center, Offset(-30, caret.center.dy));
    expect(kit.text.selection.extentOffset, 0);
    expect(lineField(tester).rectAt(0)!.left, inInclusiveRange(0, 200));
  });

  testWidgets('dragging in a field as tall as its text scrolls the page', (
    tester,
  ) async {
    final kit = LineKit(
      [for (var line = 0; line < 60; line++) 'line $line'].join('\n'),
    );
    final page = ScrollController();
    addTearDown(page.dispose);
    await kit.show(
      tester,
      lineApp(
        SingleChildScrollView(
          controller: page,
          child: Column(
            children: [
              kit.field(height: LineHeight.whole),
              const SizedBox(height: 300),
            ],
          ),
        ),
      ),
    );
    await drag(tester, const Offset(21, 10), const Offset(21, 130));
    expect(kit.text.selection.extentOffset, greaterThan(400));
    expect(page.offset, moreOrLessEquals(60 * 20 - 100, epsilon: 25));
  });

  testWidgets('the sideways range follows the view and the longest line', (
    tester,
  ) async {
    final kit = LineKit('short\n${'x' * 40}\nend');
    final field = kit.field(wrap: false);
    ScrollPosition across() => tester
        .stateList<ScrollableState>(find.byType(Scrollable))
        .map((scrollable) => scrollable.position)
        .firstWhere((position) => position.axis == Axis.horizontal);
    await kit.show(tester, lineApp(field, size: const Size(500, 100)));
    expect(across().maxScrollExtent, 0);
    await kit.show(tester, lineApp(field, size: const Size(300, 100)));
    expect(across().maxScrollExtent, moreOrLessEquals(102, epsilon: 4));
    across().jumpTo(100);
    await tester.pump();
    kit.text.value = const TextEditingValue(
      text: 'short\nend',
      selection: TextSelection.collapsed(offset: 0),
    );
    await tester.pumpAndSettle();
    expect(across().maxScrollExtent, 0);
    expect(across().pixels, 0);
  });

  testWidgets('a click after a change of theme hits the line it is on', (
    tester,
  ) async {
    final kit = LineKit('${'long ' * 30}\ntarget\nend');
    final field = kit.field(
      row: (context, line) =>
          line == 0 ? const SizedBox(height: 30, child: Text('A row')) : null,
    );
    await kit.show(tester, lineApp(field, size: const Size(200, 300)));
    await tester.pumpWidget(
      lineApp(field, size: const Size(200, 300), brightness: Brightness.dark),
    );
    await tester.pumpAndSettle();
    final target = find.byWidgetPredicate(
      (widget) => widget is LineText && widget.map.text == 'target',
    );
    await tester.tapAt(tester.getTopLeft(target) + const Offset(31, 10));
    await tester.pump(const Duration(seconds: 1));
    expect(kit.text.selection.extentOffset, 'long '.length * 30 + 1 + 3);
    expect(
      lineField(tester).rectOfLines(1, 1).top,
      tester.getTopLeft(target).dy,
    );
  });

  testWidgets('the line of the caret can change while it is out of view', (
    tester,
  ) async {
    final kit = LineKit(
      [for (var line = 0; line < 100; line++) 'line $line'].join('\n'),
    );
    kit.text.selection = const TextSelection.collapsed(offset: 3);
    await kit.show(tester, lineApp(kit.field()));
    final last = kit.text.text.length;
    lineField(tester).reveal(TextRange.collapsed(last));
    await tester.pumpAndSettle();
    kit.text.value = TextEditingValue(
      text: 'new ${kit.text.text}',
      selection: const TextSelection.collapsed(offset: 7),
    );
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(lineField(tester).rectAt(7), isNull);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pumpAndSettle();
    expect(kit.text.selection.extentOffset, 'new line 0\n'.length + 6);
    expect(lineField(tester).caretRect!.top, inInclusiveRange(0, 100));
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
}
