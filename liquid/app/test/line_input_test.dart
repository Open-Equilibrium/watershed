import 'dart:math';

import 'package:flutter/widgets.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'focus_kit.dart';
import 'line_kit.dart';

const _pieces = [
  'a',
  'word ',
  'e\u0301',
  '\u0301',
  '😀',
  '👩‍👩‍👧',
  '🇩🇪',
  'שלום ',
  'مرحبا',
  '漢字',
  '\n',
  '\r\n',
  '  x = 1;\r\n',
];

class _System {
  _System(this.tester);

  final WidgetTester tester;
  Object? _heard;
  var value = TextEditingValue.empty;

  bool get waiting => !identical(_heard, tester.testTextInput.editingState);

  void hear() {
    if (!waiting) return;
    _heard = tester.testTextInput.editingState;
    value = TextEditingValue.fromJSON(tester.testTextInput.editingState!);
  }

  void type(String typed) => say(
    TextEditingValue(
      text:
          value.selection.textBefore(value.text) +
          typed +
          value.selection.textAfter(value.text),
      selection: TextSelection.collapsed(
        offset: value.selection.start + typed.length,
      ),
    ),
  );

  void say(TextEditingValue next) {
    value = next;
    tester.testTextInput.updateEditingValue(next);
  }

  void compose(String composed) {
    final TextEditingValue(:text, :selection, :composing) = value;
    final place = composing.isValid ? composing : selection;
    say(
      TextEditingValue(
        text: text.replaceRange(place.start, place.end, composed),
        selection: TextSelection.collapsed(
          offset: place.start + composed.length,
        ),
        composing: composed.isEmpty
            ? TextRange.empty
            : TextRange(start: place.start, end: place.start + composed.length),
      ),
    );
  }

  void commit() => say(value.copyWith(composing: TextRange.empty));
}

class _Plain {
  _Plain(this.text);

  String text;
  var selection = const TextSelection.collapsed(offset: 0);
  final _done = <String>[];
  final _undone = <String>[];

  void step() {
    _done.add(text);
    _undone.clear();
  }

  void put(int start, int end, String inserted, {bool step = true}) {
    final next = text.replaceRange(start, end, inserted);
    if (step && next != text) this.step();
    text = next;
    selection = TextSelection.collapsed(offset: start + inserted.length);
  }

  void type(String typed, {bool step = true}) =>
      put(selection.start, selection.end, typed, step: step);

  void delete({required bool forward}) {
    final at = selection.extentOffset;
    if (!selection.isCollapsed) return type('');
    final characters = CharacterBoundary(text);
    if (forward) {
      put(at, characters.getTrailingTextBoundaryAt(at) ?? at, '');
    } else {
      put(characters.getLeadingTextBoundaryAt(at - 1) ?? at, at, '');
    }
  }

  bool undo() => _travel(_done, _undone);
  bool redo() => _travel(_undone, _done);

  bool _travel(List<String> from, List<String> to) {
    if (from.isEmpty) return false;
    to.add(text);
    text = from.removeLast();
    return true;
  }
}

bool _between(String text, int at) =>
    CharacterRange.at(text, at).stringBeforeLength == at;

int _edge(String text, int at) =>
    CharacterRange.at(text, at.clamp(0, text.length)).stringBeforeLength;

void main() {
  String mixed(Random random, int length) {
    final text = StringBuffer();
    while (text.length < length) {
      text.write(_pieces[random.nextInt(_pieces.length)]);
    }
    return '$text';
  }

  for (final (window, length, steps) in [
    (120, 900, 400),
    (120, 200, 300),
    (4000, 12000, 250),
  ]) {
    for (final seed in [1, 2, 3]) {
      testWidgets('editing $length characters through a window of $window '
          'changes what a plain text would change, seed $seed', (tester) async {
        final random = Random(seed);
        final plain = _Plain(mixed(random, length));
        final kit = LineKit(plain.text);
        final system = _System(tester);
        String? clipboard;
        tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          SystemChannels.platform,
          (call) async =>
              call.method == 'Clipboard.getData' ? {'text': clipboard} : null,
        );
        kit.text.selection = plain.selection;
        await kit.show(tester, lineApp(kit.field(window: window)));
        await tester.pump(const Duration(seconds: 1));

        void check(String did) {
          system.hear();
          final TextEditingValue(:text, :selection, :composing) =
              kit.text.value;
          final sent = system.value;
          expect(text, plain.text, reason: did);
          expect(selection.baseOffset, plain.selection.baseOffset, reason: did);
          expect(
            selection.extentOffset,
            plain.selection.extentOffset,
            reason: did,
          );
          final from = selection.extentOffset - sent.selection.extentOffset;
          final to = from + sent.text.length;
          expect(text.substring(from, to), sent.text, reason: did);
          expect(_between(text, from), isTrue, reason: 'start after $did');
          expect(_between(text, to), isTrue, reason: 'end after $did');
          expect(sent.text.length, lessThan(window * 2 + 40), reason: did);
          if (text.length <= window && !composing.isValid) {
            expect(sent.text, text, reason: did);
          }
          expect(composing.isValid, sent.composing.isValid, reason: did);
          if (composing.isValid) {
            expect(composing.start, sent.composing.start + from, reason: did);
            expect(composing.end, sent.composing.end + from, reason: did);
          }
        }

        int near(int at) => _edge(plain.text, at + random.nextInt(60) - 30);
        int far() => _edge(plain.text, random.nextInt(plain.text.length + 1));
        int place() =>
            random.nextBool() ? near(plain.selection.extentOffset) : far();
        String piece() => _pieces[random.nextInt(_pieces.length)];

        void outside({bool step = true}) {
          final ends = [place(), 0];
          ends[1] = random.nextBool() ? ends[0] : near(ends[0]);
          ends.sort();
          final caret = plain.selection.extentOffset;
          final inserted = random.nextInt(3) == 0 ? '' : piece();
          plain.put(ends[0], ends[1], inserted, step: step);
          plain.selection = TextSelection.collapsed(
            offset: _edge(
              plain.text,
              caret <= ends[0]
                  ? caret
                  : max(ends[0], caret + inserted.length - ends[1] + ends[0]),
            ),
          );
          kit.text.value = TextEditingValue(
            text: plain.text,
            selection: plain.selection,
          );
        }

        check('nothing');
        for (var step = 0; step < steps; step++) {
          var did = '';
          switch (random.nextInt(12)) {
            case 0 || 1 || 2:
              final typed = piece();
              did = 'typing "$typed"';
              plain.type(typed);
              system.type(typed);
            case 3:
              did = 'composing';
              final confirms = random.nextInt(4);
              for (final (index, composed) in ['k', 'か', '漢字'].indexed) {
                if (index == 0) plain.step();
                final place = system.value.composing;
                if (index == 0) {
                  plain.type(composed, step: false);
                } else {
                  final end = plain.selection.extentOffset;
                  plain.put(
                    end - place.end + place.start,
                    end,
                    composed,
                    step: false,
                  );
                }
                system.compose(composed);
                await tester.pump(const Duration(milliseconds: 600));
                check('$did $composed at step $step');
              }
              if (confirms == 0) {
                did = 'cancelling a composition';
                final end = plain.selection.extentOffset;
                plain.put(end - 2, end, '', step: false);
                system.compose('');
              } else if (confirms == 1) {
                did = 'a change from outside while composing';
                outside(step: false);
              } else {
                did = 'confirming a composition';
                system.commit();
              }
            case 4 || 5:
              did = 'backspace';
              plain.delete(forward: false);
              await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
            case 6:
              did = 'delete';
              plain.delete(forward: true);
              await tester.sendKeyEvent(LogicalKeyboardKey.delete);
            case 7:
              did = 'paste';
              clipboard = mixed(random, random.nextInt(window) + 1);
              plain.type(clipboard);
              await chord(
                tester,
                LogicalKeyboardKey.metaLeft,
                LogicalKeyboardKey.keyV,
              );
            case 8:
              did = 'undo';
              final can = plain.undo();
              await undo(tester);
              if (can) plain.selection = kit.text.selection;
            case 9:
              did = 'redo';
              final can = plain.redo();
              await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
              await undo(tester);
              await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
              if (can) plain.selection = kit.text.selection;
            case 10:
              did = 'a change from outside';
              outside();
            case 11:
              did = 'moving the selection';
              final at = place();
              plain.selection = TextSelection(
                baseOffset: random.nextInt(3) == 0 ? place() : at,
                extentOffset: at,
              );
              kit.text.selection = plain.selection;
          }
          await tester.pump(const Duration(milliseconds: 600));
          check('$did at step $step');
        }
      }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
    }
  }

  testWidgets('keys the system typed before a new window reached it land '
      'where they were typed', (tester) async {
    final random = Random(4);
    final before = mixed(random, 3000);
    final after = mixed(random, 3000);
    final kit = LineKit('$before$after');
    kit.text.selection = TextSelection.collapsed(offset: before.length);
    final system = _System(tester);
    await kit.show(tester, lineApp(kit.field(window: 120)));
    system.hear();
    var typed = '';
    for (var key = 0; key < 1500; key++) {
      final next = String.fromCharCode(97 + key % 26);
      typed += next;
      system.type(next);
      await tester.pump();
      expect(kit.text.text, '$before$typed$after', reason: 'key $key');
      expect(
        kit.text.selection.extentOffset,
        before.length + typed.length,
        reason: 'key $key',
      );
      if (random.nextInt(3) == 0) system.hear();
    }
  });

  testWidgets('a key that crossed a jump of the caret does not change the text '
      'far away', (tester) async {
    final kit = LineKit(
      [for (var line = 0; line < 500; line++) 'line $line of a file']
          .join('\n'),
    );
    kit.text.selection = const TextSelection.collapsed(offset: 100);
    final system = _System(tester);
    await kit.show(tester, lineApp(kit.field(window: 120)));
    system.hear();
    final before = kit.text.text;
    kit.text.value = TextEditingValue(
      text: before.replaceRange(90, 95, ''),
      selection: const TextSelection.collapsed(offset: 6000),
    );
    await tester.pump();
    final now = kit.text.text;
    system.type('x');
    await tester.pump();
    expect(kit.text.text, now);
    expect(system.waiting, isTrue);
    system.hear();
    system.type('y');
    await tester.pump();
    expect(kit.text.text, now.replaceRange(6000, 6000, 'y'));
  });

  testWidgets('a composition confirmed as it stands ends its undo step', (
    tester,
  ) async {
    final kit = LineKit('');
    final system = _System(tester);
    await kit.show(tester, lineApp(kit.field()));
    system.hear();
    for (final word in ['一', '二', '三']) {
      system
        ..compose('k')
        ..compose(word);
      await tester.pump(const Duration(seconds: 1));
      system.commit();
      await tester.pump(const Duration(seconds: 1));
    }
    expect(kit.text.text, '一二三');
    for (final left in ['一二', '一', '']) {
      await undo(tester);
      expect(kit.text.text, left);
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('typing in a read-only text keeps its selection', (tester) async {
    final kit = LineKit('one two');
    kit.text.selection = const TextSelection(baseOffset: 4, extentOffset: 7);
    final system = _System(tester);
    await kit.show(tester, lineApp(kit.field(readOnly: true)));
    system
      ..hear()
      ..type('x');
    await tester.pump();
    expect(kit.text.text, 'one two');
    expect(
      kit.text.selection,
      const TextSelection(baseOffset: 4, extentOffset: 7),
    );
    kit.text.selection = const TextSelection.collapsed(offset: 7);
    await tester.pump();
    system
      ..hear()
      ..type('x');
    await tester.pump();
    expect(kit.text.selection, const TextSelection.collapsed(offset: 7));
    system.hear();
    expect(system.value.text, 'one two');
  });
}
