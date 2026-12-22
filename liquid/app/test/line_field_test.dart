import 'dart:math';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/editing/line_history.dart';
import 'package:liquid/src/editing/line_look.dart';
import 'package:liquid/src/editing/lines.dart';
import 'package:liquid/src/theme/theme.dart';

import 'focus_kit.dart';

const _style = TextStyle(
  fontFamily: 'FlutterTest',
  fontSize: 10,
  height: 2,
  letterSpacing: 0,
);
const _found = Color(0xFF00FF00);

late TextEditingController _text;
late FocusNode _focus;

Finder get _field => find.byType(LineField);

LineFieldState _state(WidgetTester tester) => tester.state(_field);

Widget _app(Widget child) => MaterialApp(
  theme: liquidTheme(Brightness.light),
  home: Scaffold(
    body: Align(alignment: Alignment.topLeft, child: child),
  ),
);

void _hold(String text) {
  _text = TextEditingController(text: text);
  _focus = FocusNode();
  addTearDown(_text.dispose);
  addTearDown(_focus.dispose);
}

LineField _lineField({
  LineHeight height = LineHeight.fill,
  bool wrap = true,
  bool readOnly = false,
  int? window,
  LineLooks? look,
  Widget Function(BuildContext, int)? gutter,
  Widget? Function(BuildContext, int)? row,
  void Function(Lines, LineSplice?)? onLines,
  List<LineMark> marks = const [],
  String? hint,
}) => LineField(
  controller: _text,
  focusNode: _focus,
  style: _style,
  height: height,
  wrap: wrap,
  readOnly: readOnly,
  inputWindow: window,
  look: look,
  gutter: gutter,
  row: row,
  onLines: onLines,
  marks: marks,
  hint: hint,
  label: 'Notes',
);

Future<void> _pump(
  WidgetTester tester,
  LineField field, {
  Size size = const Size(200, 100),
  bool focus = true,
}) async {
  await tester.pumpWidget(_app(SizedBox.fromSize(size: size, child: field)));
  if (focus) _focus.requestFocus();
  await tester.pump();
  await tester.pump();
}

Offset _at(WidgetTester tester, int offset) =>
    _state(tester).rectAt(offset)!.center;

String _numbered(int count) =>
    [for (var line = 0; line < count; line++) 'line $line'].join('\n');

Map<String, dynamic> _json(TextEditingValue value) => value.toJSON();

Future<void> _send(WidgetTester tester, TextEditingValue value) async {
  tester.testTextInput.updateEditingValue(value);
  await tester.pump();
  await tester.pump();
}

TextEditingValue _remote(WidgetTester tester) =>
    TextEditingValue.fromJSON(tester.testTextInput.editingState!);

TextEditingValue _typedAt(String text, String typed) => TextEditingValue(
  text: '$text$typed',
  selection: TextSelection.collapsed(offset: text.length + typed.length),
);

class _Settling extends TextEditingController {
  _Settling(String text) : super(text: text);

  @override
  set value(TextEditingValue next) {
    final text = next.text.replaceAll('x', 'y\nz');
    super.value = text == next.text
        ? next
        : TextEditingValue(
            text: text,
            selection: TextSelection.collapsed(offset: text.length),
          );
  }
}

List<String> _calls(WidgetTester tester) => [
  for (final call in tester.testTextInput.log) call.method,
];

void main() {
  testWidgets('keys move, select and delete as in a text field', (
    tester,
  ) async {
    const start =
        'one two, three four five six\n\n  indented 👩‍👩‍👧 words here\nlast';
    const keys = [
      LogicalKeyboardKey.arrowLeft,
      LogicalKeyboardKey.arrowRight,
      LogicalKeyboardKey.arrowUp,
      LogicalKeyboardKey.arrowDown,
      LogicalKeyboardKey.backspace,
      LogicalKeyboardKey.delete,
    ];
    final other = TextEditingController(text: start);
    final otherFocus = FocusNode();
    addTearDown(other.dispose);
    addTearDown(otherFocus.dispose);
    _hold(start);
    Future<List<(String, String, int, int)>> play(
      Widget field,
      TextEditingController controller,
      FocusNode focus,
    ) async {
      final random = Random(3);
      await tester.pumpWidget(_app(SizedBox(width: 150, child: field)));
      focus.requestFocus();
      await tester.pump();
      final seen = <(String, String, int, int)>[];
      for (var step = 0; step < 400; step++) {
        if (step % 50 == 0) {
          controller.value = TextEditingValue(
            text: start,
            selection: TextSelection.collapsed(offset: random.nextInt(29)),
          );
          await tester.pump();
        }
        final held = [
          if (random.nextInt(3) == 0) LogicalKeyboardKey.shiftLeft,
          [
            null,
            null,
            LogicalKeyboardKey.altLeft,
            LogicalKeyboardKey.metaLeft,
          ][random.nextInt(4)],
        ].nonNulls.toList();
        final deletes = random.nextInt(8) == 0;
        final key = keys[deletes ? 4 + random.nextInt(2) : random.nextInt(4)];
        final caret = controller.selection.extentOffset;
        final sideways =
            key == LogicalKeyboardKey.arrowLeft ||
            key == LogicalKeyboardKey.arrowRight;
        final toEdge = held.contains(
          sideways ? LogicalKeyboardKey.metaLeft : LogicalKeyboardKey.altLeft,
        );
        if (toEdge &&
            (controller.text.startsWith('\n', max(0, caret - 1)) ||
                controller.text.endsWith('\n'))) {
          seen.add(('', '', 0, 0));
          continue;
        }
        for (final key in held) {
          await tester.sendKeyDownEvent(key);
        }
        await tester.sendKeyEvent(key);
        for (final key in held) {
          await tester.sendKeyUpEvent(key);
        }
        await tester.pump();
        final TextEditingValue(:text, :selection) = controller.value;
        seen.add((
          [...held, key].map((key) => key.keyLabel).join('+'),
          text,
          selection.baseOffset,
          selection.extentOffset,
        ));
      }
      return seen;
    }

    final expected = await play(
      TextField(
        controller: other,
        focusNode: otherFocus,
        style: _style,
        cursorWidth: 2,
        maxLines: null,
        decoration: null,
      ),
      other,
      otherFocus,
    );
    final found = await play(_lineField(height: LineHeight.fit), _text, _focus);
    for (var step = 0; step < found.length; step++) {
      expect(
        found[step],
        expected[step],
        reason: 'step $step after ${step == 0 ? null : expected[step - 1]}',
      );
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('the mouse places the caret and selects words, lines and more', (
    tester,
  ) async {
    _hold('one two\nthree four\nfive');
    await _pump(tester, _lineField(), focus: false);
    await tester.tapAt(_at(tester, 5));
    await tester.pump(const Duration(seconds: 1));
    expect(_focus.hasFocus, isTrue);
    expect(_text.selection, const TextSelection.collapsed(offset: 5));

    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.tapAt(_at(tester, 11));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pump(const Duration(seconds: 1));
    expect(
      _text.selection,
      const TextSelection(baseOffset: 5, extentOffset: 11),
    );

    final word = _at(tester, 10);
    await tester.tapAt(word);
    await tester.pump(const Duration(milliseconds: 50));
    await tester.tapAt(word);
    await tester.pump(const Duration(milliseconds: 50));
    expect(_text.selection.textInside(_text.text), 'three');
    await tester.tapAt(word);
    await tester.pump(const Duration(seconds: 1));
    expect(_text.selection.textInside(_text.text), 'three four\n');

    final mouse = await tester.startGesture(
      _at(tester, 1),
      kind: PointerDeviceKind.mouse,
    );
    await tester.pump(const Duration(seconds: 1));
    await mouse.moveTo(_at(tester, 12));
    await tester.pump();
    await mouse.up();
    await tester.pump(const Duration(seconds: 1));
    expect(
      _text.selection,
      const TextSelection(baseOffset: 1, extentOffset: 12),
    );
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('dragging past the edge scrolls and selects on', (tester) async {
    _hold(_numbered(100));
    await _pump(tester, _lineField());
    final mouse = await tester.startGesture(
      _at(tester, 2),
      kind: PointerDeviceKind.mouse,
    );
    await tester.pump(const Duration(seconds: 1));
    await mouse.moveTo(const Offset(20, 130));
    for (var frame = 0; frame < 60; frame++) {
      await tester.pump(const Duration(milliseconds: 20));
    }
    await mouse.up();
    await tester.pumpAndSettle();
    expect(_text.selection.baseOffset, 2);
    expect(
      _state(tester).lines.lineAt(_text.selection.extentOffset),
      greaterThan(8),
    );
  });

  testWidgets('deleting a selection that ends within a character takes it '
      'whole', (tester) async {
    _hold('a👩‍👩‍👧b c');
    await _pump(tester, _lineField());
    _text.selection = const TextSelection(baseOffset: 4, extentOffset: 10);
    await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
    expect(_text.text, 'a c');
  });

  testWidgets('a field that takes over a focused node takes over typing, and '
      'text a formatter refuses is taken back', (tester) async {
    _hold('one');
    await _pump(tester, _lineField());
    final text = TextEditingController(text: 'two');
    addTearDown(text.dispose);
    await tester.pumpWidget(
      _app(
        LineField(
          key: const Key('next'),
          controller: text,
          focusNode: _focus,
          style: _style,
          height: LineHeight.fit,
          inputFormatters: [FilteringTextInputFormatter.deny('!')],
        ),
      ),
    );
    await tester.pump();
    await _send(tester, _typedAt('two', '2'));
    expect((_text.text, text.text), ('one', 'two2'));
    await _send(tester, _typedAt('two2', '!'));
    expect((text.text, _remote(tester).text), ('two2', 'two2'));
  });

  testWidgets('a key in a long text lays out one line', (tester) async {
    _hold(_numbered(50000));
    await _pump(tester, _lineField(wrap: false));
    final state = _state(tester);
    expect(state.linesLaidOut, lessThan(60));

    state.reveal(const TextRange.collapsed(400000));
    await tester.pumpAndSettle();
    expect(state.rectAt(400000), isNotNull);
    await tester.tapAt(_at(tester, 400000));
    await tester.pumpAndSettle();
    state.linesLaidOut = 0;
    for (final typed in ['a', 'b', 'c']) {
      state.replace(_text.selection, typed, null);
      await tester.pumpAndSettle();
    }
    expect(state.linesLaidOut, 3);
    expect(_text.text.substring(399999, 400004), contains('abc'));

    state.linesLaidOut = 0;
    state.replace(_text.selection, '\n', null);
    await tester.pumpAndSettle();
    expect(state.linesLaidOut, lessThanOrEqualTo(3));
  });

  testWidgets('hears which lines changed before it asks for their look', (
    tester,
  ) async {
    _hold('a\nb\nc');
    final heard = <Object?>[];
    await _pump(
      tester,
      _lineField(
        onLines: (lines, splice) => heard.add((lines.count, splice)),
        look: (line, _) {
          heard.add(line);
          return const LineLook();
        },
      ),
    );
    expect(heard.first, (3, null));
    heard.clear();
    _text.value = const TextEditingValue(text: 'a\nx\ny\nc');
    await tester.pump();
    expect(heard.first, (4, (line: 1, removed: 0, added: 1)));
    expect(heard.skip(1), contains(2));
  });

  group('the system', () {
    Future<void> start(WidgetTester tester, String text, int caret) async {
      _hold(text);
      _text.selection = TextSelection.collapsed(offset: caret);
      await _pump(tester, _lineField(window: 40));
      tester.testTextInput.log.clear();
    }

    testWidgets('sees a part of the text around the caret and types into it', (
      tester,
    ) async {
      final text = _numbered(1000);
      await start(tester, text, 5000);
      final seen = _remote(tester);
      expect(seen.text.length, lessThan(80));
      expect(text, contains(seen.text));
      final at = seen.selection.extentOffset;
      expect(seen.text.substring(0, at), text.substring(5000 - at, 5000));
      await _send(
        tester,
        TextEditingValue(
          text: seen.text.replaceRange(at, at, 'xy'),
          selection: TextSelection.collapsed(offset: at + 2),
        ),
      );
      expect(_text.text, text.replaceRange(5000, 5000, 'xy'));
      expect(_text.selection, const TextSelection.collapsed(offset: 5002));
      expect(_calls(tester), isNot(contains('TextInput.setEditingState')));
    });

    testWidgets('is left alone while text is composed at the end of its part', (
      tester,
    ) async {
      final text = _numbered(1000);
      await start(tester, text, 5000);
      final seen = _remote(tester);
      final end = seen.text.length;
      await _send(
        tester,
        seen.copyWith(selection: TextSelection.collapsed(offset: end)),
      );
      final shown = _remote(tester);
      final at = shown.selection.extentOffset;
      final place = _text.selection.extentOffset;
      tester.testTextInput.log.clear();
      for (final composed in ['k', 'ka', 'かn', 'かんじ', '漢字' * 30]) {
        await _send(
          tester,
          TextEditingValue(
            text: shown.text.replaceRange(at, at, composed),
            selection: TextSelection.collapsed(offset: at + composed.length),
            composing: TextRange(start: at, end: at + composed.length),
          ),
        );
        expect(_text.text, text.replaceRange(place, place, composed));
        expect(
          _text.value.composing,
          TextRange(start: place, end: place + composed.length),
        );
      }
      expect(_calls(tester), isNot(contains('TextInput.setEditingState')));
      await _send(
        tester,
        TextEditingValue(
          text: shown.text.replaceRange(at, at, '漢字'),
          selection: TextSelection.collapsed(offset: at + 2),
        ),
      );
      expect(_text.text, text.replaceRange(place, place, '漢字'));
      expect(_text.value.composing, TextRange.empty);
    });

    testWidgets('replaces a selection larger than its part as a whole', (
      tester,
    ) async {
      final text = _numbered(1000);
      await start(tester, text, 0);
      _text.selection = const TextSelection(
        baseOffset: 100,
        extentOffset: 6000,
      );
      await tester.pump();
      final seen = _remote(tester);
      final TextSelection(start: from, end: to) = seen.selection;
      await _send(
        tester,
        TextEditingValue(
          text: seen.text.replaceRange(from, to, 'n'),
          selection: TextSelection.collapsed(offset: from + 1),
          composing: TextRange(start: from, end: from + 1),
        ),
      );
      expect(_text.text, text.replaceRange(100, 6000, 'n'));
      expect(_text.selection, const TextSelection.collapsed(offset: 101));
      expect(_text.value.composing, const TextRange(start: 100, end: 101));

      _text.selection = TextSelection(
        baseOffset: _text.text.length,
        extentOffset: 200,
      );
      await tester.pump();
      final back = _remote(tester);
      final before = _text.text;
      await _send(
        tester,
        TextEditingValue(
          text: back.text.substring(0, back.selection.start),
          selection: TextSelection.collapsed(offset: back.selection.start),
        ),
      );
      expect(_text.text, before.substring(0, 200));
    });

    testWidgets('sees all of it when no limit is set, and a new controller', (
      tester,
    ) async {
      _hold(_numbered(1000));
      _text.selection = const TextSelection.collapsed(offset: 5000);
      await _pump(tester, _lineField());
      expect(_remote(tester).text, _text.text);
      await _send(
        tester,
        _text.value.copyWith(
          composing: const TextRange(start: 4999, end: 5000),
        ),
      );
      final next = TextEditingController(text: 'other');
      addTearDown(next.dispose);
      _text = next;
      await _pump(tester, _lineField());
      expect(_remote(tester).text, 'other');
      expect(tester.testTextInput.editingState, containsPair('text', 'other'));
      expect(_json(_remote(tester))['composingBase'], -1);
    });
  });

  testWidgets('formatters see the whole text, undo takes back whole steps', (
    tester,
  ) async {
    _hold('one\ntwo');
    final seen = <String>[];
    await tester.pumpWidget(
      _app(
        SizedBox(
          height: 100,
          child: LineField(
            controller: _text,
            focusNode: _focus,
            style: _style,
            height: LineHeight.fill,
            inputWindow: 4,
            inputFormatters: [
              TextInputFormatter.withFunction((before, now) {
                seen.add(now.text);
                return now.copyWith(text: now.text.replaceAll('x', 'y'));
              }),
            ],
          ),
        ),
      ),
    );
    _focus.requestFocus();
    await tester.pump();
    await tester.pump();
    final remote = _remote(tester);
    await _send(
      tester,
      TextEditingValue(
        text: '${remote.text}x',
        selection: TextSelection.collapsed(offset: remote.text.length + 1),
      ),
    );
    expect(seen, ['one\ntwox']);
    expect(_text.text, 'one\ntwoy');
    expect('one\ntwoy', endsWith(_remote(tester).text));
    await tester.pump(const Duration(seconds: 1));
    await undo(tester);
    expect(_text.text, 'one\ntwo');
    expect(_text.selection, const TextSelection.collapsed(offset: 7));
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('hidden parts and chips are crossed and deleted whole', (
    tester,
  ) async {
    _hold('- a @file b\nnext');
    LineLook look(int line, Lines lines) => line > 0
        ? const LineLook()
        : const LineLook(
            lead: 2,
            pieces: [
              LinePiece.hidden(2),
              LinePiece(2),
              LinePiece.chip(5, SizedBox(width: 30, height: 10)),
              LinePiece(2, TextStyle(color: _found)),
            ],
          );
    await _pump(tester, _lineField(look: look));
    _text.selection = const TextSelection.collapsed(offset: 4);
    await tester.pump();
    final caret = _state(tester).caretRect!.left;
    await key(tester, LogicalKeyboardKey.arrowRight);
    expect(_text.selection.extentOffset, 9);
    expect(_state(tester).caretRect!.left, caret + 30);
    await key(tester, LogicalKeyboardKey.backspace);
    expect(_text.text, '- a  b\nnext');
    _text.selection = const TextSelection.collapsed(offset: 7);
    await key(tester, LogicalKeyboardKey.arrowUp);
    expect(_text.selection.extentOffset, 2);
    await key(tester, LogicalKeyboardKey.arrowLeft);
    expect(_text.selection.extentOffset, 2);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('lines without wrapping scroll sideways, numbers stay', (
    tester,
  ) async {
    _hold('${'wide ' * 40}\nshort');
    await _pump(
      tester,
      _lineField(
        wrap: false,
        gutter: (_, line) => SizedBox(width: 30, child: Text('${line + 1}')),
      ),
    );
    final number = tester.getTopLeft(find.text('1'));
    expect(tester.getTopLeft(find.text('2')).dy, number.dy + 20);
    await key(tester, LogicalKeyboardKey.arrowUp);
    await chord(
      tester,
      LogicalKeyboardKey.metaLeft,
      LogicalKeyboardKey.arrowRight,
    );
    expect(_text.selection.extentOffset, 200);
    final caret = _state(tester).caretRect!;
    expect(caret.right, lessThanOrEqualTo(200));
    expect(caret.left, greaterThan(100));
    expect(tester.getTopLeft(find.text('1')), number);
    await tester.tapAt(caret.center - const Offset(30, 0));
    await tester.pump(const Duration(seconds: 1));
    expect(_text.selection.extentOffset, 197);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a row between lines is on its own and keeps what is in it', (
    tester,
  ) async {
    _hold(_numbered(200));
    final note = GlobalKey();
    late Lines shown;
    Widget? row(BuildContext context, int line) => shown.shown(line) == 'line 1'
        ? TextField(key: note, style: _style)
        : null;
    await _pump(
      tester,
      _lineField(row: row, onLines: (lines, _) => shown = lines),
    );
    final field = find.byKey(note);
    final second = _at(tester, _text.text.indexOf('line 2'));
    expect(second.dy, greaterThan(tester.getBottomLeft(field).dy));
    final before = _text.value;
    await tester.tap(field);
    await tester.pump(const Duration(seconds: 1));
    expect(_focus.hasFocus, isFalse);
    expect(
      LineFieldState.of(FocusManager.instance.primaryFocus!.context),
      isNull,
    );
    await tester.enterText(field, 'why?');
    await tester.pump();
    expect(_text.value, before);

    _focus.requestFocus();
    await tester.pump();
    _state(tester).reveal(TextRange.collapsed(_text.text.length));
    await tester.pumpAndSettle();
    _state(tester).replace(const TextRange.collapsed(0), 'new\n', null);
    await tester.pumpAndSettle();
    expect(find.text('why?'), findsOneWidget);
    expect(
      tester.getTopLeft(field).dy,
      greaterThan(_at(tester, _text.text.indexOf('line 1')).dy),
    );
  });

  testWidgets('reads and copies but does not change when read-only', (
    tester,
  ) async {
    _hold('one two\nthree');
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied = (call.arguments as Map)['text'] as String;
        }
        return null;
      },
    );
    await _pump(tester, _lineField(readOnly: true));
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyA);
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyX);
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyC);
    expect(copied, 'one two\nthree');
    await key(tester, LogicalKeyboardKey.backspace);
    await _send(tester, const TextEditingValue(text: 'typed'));
    expect(_text.text, 'one two\nthree');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('shows what a search found over the colours of the text', (
    tester,
  ) async {
    _hold('find me and me');
    await _pump(
      tester,
      _lineField(
        look: (_, _) =>
            const LineLook(pieces: [LinePiece(6, TextStyle(color: _found))]),
        marks: const [
          LineMark(TextRange(start: 5, end: 7), _found),
          LineMark(TextRange(start: 12, end: 14), _found, wave: true),
        ],
      ),
    );
    expect(
      _field,
      paints
        ..rect(rect: const Rect.fromLTWH(50, 0, 20, 20), color: _found)
        ..path(color: _found, style: PaintingStyle.stroke),
    );
  });

  testWidgets('grows with its text up to the room it has', (tester) async {
    _hold('');
    await tester.pumpWidget(
      _app(
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 100, maxWidth: 200),
          child: LineField(
            controller: _text,
            focusNode: _focus,
            style: _style,
            minLines: 2,
            hint: 'Write',
          ),
        ),
      ),
    );
    expect(tester.getSize(_field).height, 40);
    expect(find.text('Write'), findsOneWidget);
    _text.text = 'a\nb\nc';
    await tester.pumpAndSettle();
    expect(tester.getSize(_field).height, 60);
    expect(find.text('Write'), findsNothing);
    _focus.requestFocus();
    await tester.pump();
    _state(tester).replace(
      TextRange.collapsed(_text.text.length),
      '\n${_numbered(20)}',
      SelectionChangedCause.keyboard,
    );
    await tester.pumpAndSettle();
    expect(tester.getSize(_field).height, 100);
    expect(_state(tester).caretRect!.bottom, lessThanOrEqualTo(100));
  });

  testWidgets('in a page it lays out only the lines in view', (tester) async {
    _hold([for (var i = 0; i < 2000; i++) 'word ' * (i % 9)].join('\n'));
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(
      _app(
        SizedBox(
          width: 200,
          height: 300,
          child: SingleChildScrollView(
            controller: scroll,
            child: Column(
              children: [
                const SizedBox(height: 500),
                _lineField(height: LineHeight.whole),
                const SizedBox(height: 500),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final state = _state(tester);
    expect(state.linesLaidOut, lessThan(150));
    scroll.jumpTo(20000);
    await tester.pumpAndSettle();
    expect(state.linesLaidOut, lessThan(400));
    final line = state.lines.lineAt(state.offsetAt(const Offset(1, 150)));
    final rect = state.rectAt(state.lines.startOf(line))!;
    expect(rect.top, closeTo(150, 80));

    state.reveal(TextRange.collapsed(_text.text.length));
    await tester.pumpAndSettle();
    expect(state.rectAt(_text.text.length)!.bottom, lessThanOrEqualTo(300));
    expect(state.rectAt(_text.text.length)!.top, greaterThanOrEqualTo(0));
  });

  testWidgets('the first line in view stays while lines above are measured', (
    tester,
  ) async {
    _hold([for (var i = 0; i < 500; i++) 'm ' * (i * 7 % 40)].join('\n'));
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(
      _app(
        SizedBox(
          width: 200,
          height: 200,
          child: LineField(
            controller: _text,
            focusNode: _focus,
            style: _style,
            height: LineHeight.fill,
            scrollController: scroll,
          ),
        ),
      ),
    );
    final state = _state(tester);
    state.reveal(TextRange.collapsed(state.lines.startOf(300)), alignment: 0);
    await tester.pumpAndSettle();
    expect(state.rectAt(state.lines.startOf(300))!.top, closeTo(0, 1));
    for (var step = 0; step < 20; step++) {
      final line = state.lines.lineAt(state.offsetAt(const Offset(1, 100)));
      final before = state.rectAt(state.lines.startOf(line))!.top;
      scroll.jumpTo(scroll.offset - 60);
      await tester.pump();
      expect(
        state.rectAt(state.lines.startOf(line))!.top,
        closeTo(before + 60, 1),
      );
    }
  });

  testWidgets('a screen reader has one text field and the rows beside it', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    _hold('one\ntwo');
    await _pump(
      tester,
      _lineField(
        look: (line, _) => line == 0
            ? const LineLook()
            : LineLook(
                pieces: [
                  LinePiece.chip(
                    3,
                    Semantics(
                      label: 'A chip',
                      child: const SizedBox(width: 30, height: 10),
                    ),
                  ),
                ],
              ),
        row: (_, line) => line == 0 ? const Text('A comment') : null,
      ),
    );
    _text.selection = const TextSelection(baseOffset: 0, extentOffset: 3);
    await tester.pump();
    final node = tester.getSemantics(find.bySemanticsLabel('Notes'));
    expect(
      node,
      isSemantics(
        label: 'Notes',
        value: 'one\ntwo',
        isTextField: true,
        isMultiline: true,
        isFocused: true,
        hasSetSelectionAction: true,
        hasSetTextAction: true,
        hasCopyAction: true,
      ),
    );
    expect(node.getSemanticsData().textSelection, _text.selection);
    expect(find.bySemanticsLabel('A comment'), findsOneWidget);
    expect(find.bySemanticsLabel('A chip'), findsOneWidget);
    expect(find.bySemanticsLabel('one'), findsNothing);
    tester.semantics.performAction(
      find.semantics.byLabel('Notes'),
      SemanticsAction.setText,
      args: 'spoken',
    );
    expect(_text.text, 'spoken');
    semantics.dispose();
  });

  testWidgets('lines and steps back follow the text a formatter or the '
      'controller makes of an edit', (tester) async {
    for (var seed = 0; seed < 10; seed++) {
      final random = Random(seed);
      const start = 'one\ntwo\n\nthree four\nfive';
      _hold(start);
      _text = _Settling(start);
      addTearDown(_text.dispose);
      final history = LineHistory();
      await _pump(
        tester,
        LineField(
          controller: _text,
          focusNode: _focus,
          style: _style,
          history: history,
          inputFormatters: [
            TextInputFormatter.withFunction(
              (_, next) => next.copyWith(text: next.text.replaceAll('b', 'c')),
            ),
          ],
        ),
      );
      final states = [start];
      var at = 0;
      for (var step = 0; step < 60; step++) {
        final text = states[at];
        switch (random.nextInt(4)) {
          case 0:
            _state(tester).undo();
            at = max(0, at - 1);
          case 1:
            _state(tester).redo();
            at = min(states.length - 1, at + 1);
          default:
            final from = random.nextInt(text.length + 1);
            final to = min(text.length, from + random.nextInt(6));
            final typed = ['', 'a', 'b', 'x', '\n', 'x\nb'][random.nextInt(6)];
            history.single(
              () => _state(tester).replace(
                TextRange(start: from, end: to),
                typed,
                SelectionChangedCause.keyboard,
              ),
            );
            final next = text
                .replaceRange(from, to, typed)
                .replaceAll('b', 'c')
                .replaceAll('x', 'y\nz');
            if (next != text) {
              states
                ..length = at + 1
                ..add(next);
              at++;
            }
        }
        await tester.pump();
        final reason = 'seed $seed, step $step';
        expect(_text.text, states[at], reason: reason);
        final lines = _state(tester).lines;
        final fresh = Lines(states[at]);
        expect(lines.text, fresh.text, reason: reason);
        expect(
          [for (var line = 0; line < lines.count; line++) lines.startOf(line)],
          [for (var line = 0; line < fresh.count; line++) fresh.startOf(line)],
          reason: reason,
        );
      }
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('stays in a lazy list while it has the focus', (tester) async {
    _hold('one');
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(
      _app(
        ListView(
          controller: scroll,
          children: [
            _lineField(height: LineHeight.whole),
            for (var i = 0; i < 50; i++) const SizedBox(height: 200),
          ],
        ),
      ),
    );
    _focus.requestFocus();
    await tester.pump();
    scroll.jumpTo(5000);
    await tester.pumpAndSettle();
    expect(find.byType(LineField, skipOffstage: false), findsOneWidget);
    expect(_focus.hasFocus, isTrue);
    _focus.unfocus();
    await tester.pumpAndSettle();
    expect(find.byType(LineField, skipOffstage: false), findsNothing);
  });
}
