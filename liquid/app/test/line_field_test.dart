import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/editing/line_look.dart';
import 'package:liquid/src/editing/line_text.dart';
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
  theme: liquidTheme(.light),
  home: Scaffold(
    body: Align(alignment: .topLeft, child: child),
  ),
);

void _hold(String text) {
  _text = TextEditingController(text: text);
  _focus = FocusNode();
  addTearDown(_text.dispose);
  addTearDown(_focus.dispose);
}

LineField _lineField({
  LineHeight height = .fill,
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

String _numbered(int count) =>
    [for (var line = 0; line < count; line++) 'line $line'].join('\n');

Map<String, dynamic> _json(TextEditingValue value) => value.toJSON();

Future<void> _send(WidgetTester tester, TextEditingValue value) async {
  tester.testTextInput.updateEditingValue(value);
  await tester.pump();
  await tester.pump();
}

TextEditingValue _remote(WidgetTester tester) =>
    .fromJSON(tester.testTextInput.editingState!);

void main() {
  testWidgets('a blinking caret paints only its own line and rests lit after '
      'ten seconds without a key', (tester) async {
    _hold('one\ntwo\nthree');
    await tester.pumpWidget(_app(_lineField()));
    _focus.requestFocus();
    _text.selection = const .collapsed(offset: 5);
    await tester.pump();
    await tester.pump();
    await tester.binding.delayed(const Duration(milliseconds: 500));
    final lines = tester.renderObjectList<RenderLineText>(
      find.byType(LineText),
    );
    List<bool> painting() => [for (final line in lines) line.debugNeedsPaint];
    expect(painting(), [false, true, false]);
    await tester.pump(const Duration(seconds: 10));
    await tester.pump();
    expect(_state(tester).inkOf(lines.elementAt(1).id).caret, 1);
    await tester.binding.delayed(const Duration(seconds: 1));
    expect(painting(), [false, false, false]);
    for (final wake in [
      () => tester.sendKeyEvent(.shiftLeft),
      () => tester.tapAt(const Offset(700, 500)),
    ]) {
      await wake();
      await tester.pump(const Duration(milliseconds: 100));
      await tester.binding.delayed(const Duration(milliseconds: 500));
      expect(painting(), contains(true));
      await tester.pump(const Duration(seconds: 11));
      await tester.pump();
      expect(painting(), [false, false, false]);
    }
  });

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
            selection: .collapsed(offset: random.nextInt(29)),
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
    final found = await play(_lineField(height: .fit), _text, _focus);
    for (var step = 0; step < found.length; step++) {
      expect(
        found[step],
        expected[step],
        reason: 'step $step after ${step == 0 ? null : expected[step - 1]}',
      );
    }
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('dragging past the edge scrolls and selects on', (tester) async {
    _hold([for (var line = 0; line < 100; line++) 'line $line'].join('\n'));
    await _pump(tester, _lineField());
    final from = _state(tester).rectAt(2)!.center;
    final mouse = await tester.startGesture(from, kind: .mouse);
    await tester.pump(const Duration(seconds: 1));
    await mouse.moveTo(const Offset(20, 130));
    for (var frame = 0; frame < 60; frame++) {
      await tester.pump(const Duration(milliseconds: 20));
    }
    await mouse.up();
    await tester.pumpAndSettle();
    final end = _text.selection.extentOffset;
    expect(_state(tester).lines.lineAt(end), greaterThan(8));
  });

  testWidgets('a shift-click extends the selection', (tester) async {
    _hold('one two\nthree four');
    await _pump(tester, _lineField());
    _text.selection = const .collapsed(offset: 5);
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.tapAt(_state(tester).rectAt(11)!.center);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pump(const Duration(seconds: 1));
    expect((_text.selection.baseOffset, _text.selection.extentOffset), (5, 11));
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('a double click past a line end takes its last word', (
    tester,
  ) async {
    _hold('foo bar\nend');
    await _pump(tester, _lineField());
    for (var click = 0; click < 2; click++) {
      await tester.tapAt(const Offset(72.5, 10), kind: .mouse);
      await tester.pump(const Duration(milliseconds: 50));
    }
    expect((_text.selection.start, _text.selection.end), (4, 7));
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('the caret line can change while it is out of view', (
    tester,
  ) async {
    _hold([for (var line = 0; line < 100; line++) 'line $line'].join('\n'));
    _text.selection = const .collapsed(offset: 3);
    await _pump(tester, _lineField());
    _state(tester).reveal(.collapsed(_text.text.length));
    await tester.pumpAndSettle();
    _text.value = TextEditingValue(
      text: 'new ${_text.text}',
      selection: const .collapsed(offset: 7),
    );
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(_state(tester).rectAt(7), isNull);
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('a cut does not change a read-only field', (tester) async {
    _hold('one two');
    await _pump(tester, _lineField(readOnly: true));
    await chord(tester, .metaLeft, .keyA);
    await chord(tester, .metaLeft, .keyX);
    expect(_text.text, 'one two');
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('a tap behind drawn pieces lands at the offset of the text', (
    tester,
  ) async {
    const mark = LinePiece.drawn('**', TextStyle(color: _found));
    _hold('a bold b');
    await _pump(
      tester,
      _lineField(
        look: (line, _) =>
            const LineLook(pieces: [LinePiece(2), mark, LinePiece(4), mark]),
      ),
    );
    await tester.tapAt(tester.getTopLeft(_field) + const Offset(82, 10));
    await tester.pump(const Duration(seconds: 1));
    expect(_text.selection.extentOffset, 6);
  });

  testWidgets('the system is left alone while it composes a long text', (
    tester,
  ) async {
    _hold([for (var line = 0; line < 1000; line++) 'line $line'].join('\n'));
    _text.selection = const .collapsed(offset: 5000);
    await _pump(tester, _lineField(window: 40));
    final shown = _remote(tester);
    final at = shown.selection.extentOffset;
    tester.testTextInput.log.clear();
    await _send(
      tester,
      TextEditingValue(
        text: shown.text.replaceRange(at, at, '漢字' * 30),
        selection: .collapsed(offset: at + 60),
        composing: TextRange(start: at, end: at + 60),
      ),
    );
    expect(
      tester.testTextInput.log.map((call) => call.method),
      isNot(contains('TextInput.setEditingState')),
    );
  });

  testWidgets('a right-to-left field starts its lines at the right', (
    tester,
  ) async {
    _hold('abc');
    final field = SizedBox(width: 200, height: 100, child: _lineField());
    await tester.pumpWidget(
      _app(Directionality(textDirection: .rtl, child: field)),
    );
    expect(_state(tester).rectAt(0)!.left, greaterThan(100));
  });

  testWidgets('deleting a selection that ends within a character takes it '
      'whole', (tester) async {
    _hold('a👩‍👩‍👧b c');
    await _pump(tester, _lineField());
    _text.selection = const TextSelection(baseOffset: 4, extentOffset: 10);
    await tester.sendKeyEvent(.backspace);
    expect(_text.text, 'a c');
  });

  testWidgets('a row between lines keeps what is in it once scrolled away', (
    tester,
  ) async {
    _hold([for (var line = 0; line < 200; line++) 'line $line'].join('\n'));
    final note = GlobalKey();
    late Lines shown;
    Widget? row(BuildContext context, int line) => shown.shown(line) == 'line 1'
        ? TextField(key: note, style: _style)
        : null;
    await _pump(
      tester,
      _lineField(row: row, onLines: (lines, _) => shown = lines),
    );
    await tester.enterText(find.byKey(note), 'why?');
    _focus.requestFocus();
    await tester.pump();
    _state(tester).reveal(.collapsed(_text.text.length));
    await tester.pumpAndSettle();
    _state(tester).replace(const .collapsed(0), 'new\n', null);
    await tester.pumpAndSettle();
    expect(find.text('why?'), findsOneWidget);
  });

  testWidgets('a key in a long text lays out one line', (tester) async {
    _hold('line\n' * 200);
    await _pump(tester, _lineField(wrap: false));
    _text.selection = const .collapsed(offset: 0);
    await tester.pumpAndSettle();
    _state(tester).linesLaidOut = 0;
    _state(tester).replace(_text.selection, 'a', null);
    await tester.pumpAndSettle();
    expect(_state(tester).linesLaidOut, 1);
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
    testWidgets('sees all of it when no limit is set, and a new controller', (
      tester,
    ) async {
      _hold(_numbered(1000));
      _text.selection = const .collapsed(offset: 5000);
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
    final befores = <String>[];
    await tester.pumpWidget(
      _app(
        SizedBox(
          height: 100,
          child: LineField(
            controller: _text,
            focusNode: _focus,
            style: _style,
            height: .fill,
            inputWindow: 4,
            onEdit: (_, before) => befores.add(before.text),
            inputFormatters: [
              .withFunction((before, now) {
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
        selection: .collapsed(offset: remote.text.length + 1),
      ),
    );
    expect(seen, ['one\ntwox']);
    expect(befores, ['one\ntwo']);
    expect(_text.text, 'one\ntwoy');
    expect('one\ntwoy', endsWith(_remote(tester).text));
    await tester.pump(const Duration(seconds: 1));
    await undo(tester);
    expect(_text.text, 'one\ntwo');
    expect(_text.selection, const TextSelection.collapsed(offset: 7));
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('hidden parts and chips are crossed and deleted whole', (
    tester,
  ) async {
    _hold('- a @file b\nnext');
    LineLook look(int line, Lines lines) => line > 0
        ? const LineLook()
        : const LineLook(
            lead: 2,
            pieces: [
              .hidden(2),
              LinePiece(2),
              .chip(5, SizedBox(width: 30, height: 10)),
              LinePiece(2, TextStyle(color: _found)),
            ],
          );
    await _pump(tester, _lineField(look: look));
    _text.selection = const .collapsed(offset: 4);
    await tester.pump();
    final caret = _state(tester).caretRect!.left;
    await key(tester, .arrowRight);
    expect(_text.selection.extentOffset, 9);
    expect(_state(tester).caretRect!.left, caret + 30);
    await key(tester, .backspace);
    expect(_text.text, '- a  b\nnext');
    _text.selection = const .collapsed(offset: 7);
    await key(tester, .arrowUp);
    expect(_text.selection.extentOffset, 2);
    await key(tester, .arrowLeft);
    expect(_text.selection.extentOffset, 2);
  }, variant: TargetPlatformVariant.only(.macOS));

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
    await key(tester, .arrowUp);
    await chord(tester, .metaLeft, .arrowRight);
    expect(_text.selection.extentOffset, 200);
    final caret = _state(tester).caretRect!;
    expect(caret.right, lessThanOrEqualTo(200));
    expect(caret.left, greaterThan(100));
    expect(tester.getTopLeft(find.text('1')), number);
    await tester.tapAt(caret.center - const Offset(30, 0));
    await tester.pump(const Duration(seconds: 1));
    expect(_text.selection.extentOffset, 197);
  }, variant: TargetPlatformVariant.only(.macOS));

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
        ..rect(rect: const .fromLTWH(50, 0, 20, 20), color: _found)
        ..path(color: _found, style: .stroke),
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
    _state(
      tester,
    ).replace(.collapsed(_text.text.length), '\n${_numbered(20)}', .keyboard);
    await tester.pumpAndSettle();
    expect(tester.getSize(_field).height, 100);
    expect(_state(tester).caretRect!.bottom, lessThanOrEqualTo(100));
  });

  testWidgets('in a page it lays out only the lines in view', (tester) async {
    _hold('word\n' * 2000);
    final field = _lineField(height: .whole);
    await tester.pumpWidget(
      _app(SizedBox(height: 300, child: SingleChildScrollView(child: field))),
    );
    await tester.pumpAndSettle();
    expect(_state(tester).linesLaidOut, lessThan(150));
  });

  testWidgets('a screen reader can set the text', (tester) async {
    final semantics = tester.ensureSemantics();
    _hold('one');
    await _pump(tester, _lineField());
    final notes = find.semantics.byLabel('Notes');
    tester.semantics.performAction(notes, .setText, args: 'spoken');
    expect(_text.text, 'spoken');
    semantics.dispose();
  });

  testWidgets('a soft break in prose starts a row', (tester) async {
    _hold('one\u2028two');
    final field = LineField(
      controller: _text,
      focusNode: _focus,
      style: _style,
      height: .fill,
      prose: true,
    );
    await _pump(tester, field);
    expect(_state(tester).rectAt(4)!.left, _state(tester).rectAt(0)!.left);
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
            height: .fill,
            scrollController: scroll,
          ),
        ),
      ),
    );
    final state = _state(tester);
    state.reveal(.collapsed(state.lines.startOf(300)), alignment: 0);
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

  testWidgets('stays in a lazy list while it has the focus', (tester) async {
    _hold('one');
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(
      _app(
        ListView(
          controller: scroll,
          children: [
            _lineField(height: .whole),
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
