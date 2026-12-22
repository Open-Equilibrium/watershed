import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/theme/theme.dart';

const _style = TextStyle(
  fontFamily: 'FlutterTest',
  fontSize: 10,
  height: 2,
  letterSpacing: 0,
);
const _mixed = 'one two\nשלום עולם טוב מאוד לכולם\nab שלום cd\n\nאב 12 cd';

void main() {
  late TextEditingController text;
  late FocusNode focus;

  Future<void> show(
    WidgetTester tester,
    ui.TextDirection direction,
    Widget field,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Scaffold(
          body: Align(
            alignment: Alignment.topLeft,
            child: Directionality(
              textDirection: direction,
              child: SizedBox(width: 150, height: 300, child: field),
            ),
          ),
        ),
      ),
    );
    focus.requestFocus();
    await tester.pump();
    await tester.pump();
  }

  Widget native() => TextField(
    controller: text,
    focusNode: focus,
    style: _style,
    cursorWidth: 2,
    maxLines: null,
    decoration: null,
  );
  Widget lines() => LineField(
    controller: text,
    focusNode: focus,
    style: _style,
    height: LineHeight.fit,
  );

  Offset nativeCaret(WidgetTester tester, int offset) {
    final editable = tester
        .state<EditableTextState>(find.byType(EditableText))
        .renderEditable;
    return editable.localToGlobal(
      editable.getLocalRectForCaret(TextPosition(offset: offset)).center,
    );
  }

  Offset linesCaret(WidgetTester tester, int offset) => tester
      .state<LineFieldState>(find.byType(LineField))
      .rectAt(offset, TextAffinity.downstream)!
      .center;

  Future<(List<Offset>, List<int>, List<(int, int)>)> play(
    WidgetTester tester,
    ui.TextDirection direction,
    Widget field,
    Offset Function(WidgetTester, int) caret,
  ) async {
    await show(tester, direction, field);
    final carets = [
      for (var offset = 0; offset <= _mixed.length; offset++)
        caret(tester, offset),
    ];
    final taps = <int>[];
    for (var y = 10.0; y < 120; y += 20) {
      for (var x = 7.0; x < 150; x += 20) {
        await tester.tapAt(Offset(x, y), kind: ui.PointerDeviceKind.mouse);
        await tester.pump(const Duration(milliseconds: 600));
        taps.add(text.selection.extentOffset);
      }
    }
    final keys = <(int, int)>[];
    for (final key in [
      LogicalKeyboardKey.arrowLeft,
      LogicalKeyboardKey.arrowRight,
    ]) {
      for (final held in [
        null,
        LogicalKeyboardKey.shiftLeft,
        LogicalKeyboardKey.altLeft,
      ]) {
        for (final from in [3, 12, 20, 38]) {
          text.selection = TextSelection.collapsed(offset: from);
          await tester.pump();
          for (var step = 0; step < 4; step++) {
            if (held != null) await tester.sendKeyDownEvent(held);
            await tester.sendKeyEvent(key);
            if (held != null) await tester.sendKeyUpEvent(held);
            await tester.pump();
            keys.add((text.selection.baseOffset, text.selection.extentOffset));
          }
        }
      }
    }
    return (carets, taps, keys);
  }

  for (final direction in ui.TextDirection.values) {
    testWidgets(
      'text of both directions in a ${direction.name} field has its caret, '
      'clicks and arrow keys where a text field has them',
      (tester) async {
        text = TextEditingController(text: _mixed);
        focus = FocusNode();
        addTearDown(text.dispose);
        addTearDown(focus.dispose);
        final (carets, taps, keys) = await play(
          tester,
          direction,
          native(),
          nativeCaret,
        );
        final (ourCarets, ourTaps, ourKeys) = await play(
          tester,
          direction,
          lines(),
          linesCaret,
        );
        for (var offset = 0; offset < carets.length; offset++) {
          expect(
            ourCarets[offset],
            offsetMoreOrLessEquals(carets[offset], epsilon: 3),
            reason: 'offset $offset',
          );
        }
        for (final (index, tap) in taps.indexed) {
          final ours = ourTaps[index];
          final pastBreak = _mixed.startsWith('\n', ours) && tap == ours + 1;
          expect(
            carets[ours],
            offsetMoreOrLessEquals(carets[pastBreak ? ours : tap], epsilon: 3),
            reason: 'click $index',
          );
        }
        expect(ourKeys, keys);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.macOS),
    );
  }
}
