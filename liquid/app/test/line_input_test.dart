import 'dart:math';

import 'package:flutter/widgets.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/text_change.dart';

import 'focus_kit.dart';
import 'line_kit.dart';
import 'mac_input.dart';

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

  void cross(int start, int end, String typed) {
    final caret = selection;
    put(start, end, typed);
    final after = follow(caret, start, end, typed.length);
    selection = TextSelection(
      baseOffset: caret.baseOffset < caret.extentOffset
          ? min(caret.baseOffset, after.baseOffset)
          : after.baseOffset,
      extentOffset: caret.extentOffset < caret.baseOffset
          ? min(caret.extentOffset, after.extentOffset)
          : after.extentOffset,
    );
  }

  static TextSelection follow(
    TextSelection selection,
    int start,
    int end,
    int inserted,
  ) => TextSelection(
    baseOffset: shifted(selection.baseOffset, start, end, inserted),
    extentOffset: shifted(selection.extentOffset, start, end, inserted),
  );

  static int shifted(int at, int start, int end, int inserted) =>
      at >= end ? at + inserted - end + start : min(at, start);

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

  void forget() {
    _done.clear();
    _undone.clear();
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

bool _twice(String text, String part) =>
    text.indexOf(part) != text.lastIndexOf(part);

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
        final system = MacInput(tester);
        String? clipboard;
        tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          SystemChannels.platform,
          (call) async =>
              call.method == 'Clipboard.getData' ? {'text': clipboard} : null,
        );
        kit.text.selection = plain.selection;
        await kit.show(tester, lineApp(kit.field(window: window)));
        await tester.pump(const Duration(seconds: 1));

        var stretch = (from: 0, whole: plain.selection);
        void check(String did) {
          system.hear();
          final TextEditingValue(:text, :selection, :composing) =
              kit.text.value;
          final sent = (
            text: system.text,
            selection: system.selection,
            composing: system.marked,
          );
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
          stretch = (from: from, whole: selection);
          expect(_between(text, from), isTrue, reason: 'start after $did');
          expect(_between(text, to), isTrue, reason: 'end after $did');
          expect(sent.text.length, lessThan(window * 2 + 100), reason: did);
          if (text.length <= window && !composing.isValid) {
            expect(sent.text, text, reason: did);
          }
          final marked = composing.isValid && !composing.isCollapsed;
          expect(
            marked,
            sent.composing.isValid && !sent.composing.isCollapsed,
            reason: did,
          );
          if (marked) {
            expect(composing.start, sent.composing.start + from, reason: did);
            expect(composing.end, sent.composing.end + from, reason: did);
          }
        }

        String piece() => _pieces[random.nextInt(_pieces.length)];

        Future<void> typing(int keys) async {
          for (; keys > 0; keys--) {
            final repeated = system.repeated;
            final typed = piece();
            plain.type(typed);
            await system.type(typed);
            await tester.pump(const Duration(milliseconds: 600));
            check('typing "$typed"');
            expect(system.repeated, repeated, reason: 'typing "$typed"');
            await tester.pump();
          }
        }

        int near(int at) => _edge(plain.text, at + random.nextInt(60) - 30);
        int far() => _edge(plain.text, random.nextInt(plain.text.length + 1));
        int place() =>
            random.nextBool() ? near(plain.selection.extentOffset) : far();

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
          switch (random.nextInt(16)) {
            case 0 || 1 || 2:
              did = 'typing';
              await typing(1 + random.nextInt(3));
            case 3:
              did = 'composing';
              final start = plain.selection.start;
              var length = 0;
              Future<void> compose(String composed, [TextSelection? at]) async {
                if (length == 0) {
                  plain.step();
                  plain.type(composed, step: false);
                } else {
                  plain.put(start, start + length, composed, step: false);
                }
                length = composed.length;
                if (at != null) {
                  plain.selection = TextSelection(
                    baseOffset: start + at.start,
                    extentOffset: start + at.end,
                  );
                }
                await system.compose(composed, clause: at);
                await tester.pump(const Duration(milliseconds: 600));
                check('$did "$composed" at step $step');
              }

              final most = 1 + random.nextInt(60);
              final whole = 'きょうはtokyoいい' * 6;
              for (var at = 1; at < most; at += 1 + random.nextInt(9)) {
                await compose(whole.substring(0, at));
              }
              for (var turn = random.nextInt(4); turn >= 0; turn--) {
                final words = '東京は良い天気' * 9;
                final converted = words.substring(0, 1 + random.nextInt(60));
                final clause = random.nextInt(converted.length);
                await compose(
                  converted,
                  TextSelection(
                    baseOffset: clause,
                    extentOffset:
                        clause + random.nextInt(converted.length - clause + 1),
                  ),
                );
              }
              switch (random.nextInt(5)) {
                case 0:
                  did = 'cancelling a composition';
                  plain.put(start, start + length, '', step: false);
                  await system.compose('');
                case 1:
                  did = 'a change from outside while composing';
                  outside(step: false);
                case 2 || 3:
                  did = 'confirming a composition as other text';
                  final last = piece();
                  plain.put(start, start + length, last, step: false);
                  await system.type(last);
                default:
                  did = 'confirming a composition';
                  plain.selection = TextSelection.collapsed(
                    offset: start + length,
                  );
                  await system.confirm();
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
            case 12 || 13:
              did = 'typing while the app changes something';
              var (:from, :whole) = stretch;
              switch (random.nextInt(4)) {
                case 0:
                  did = '$did, all selected';
                  plain.selection = TextSelection(
                    baseOffset: 0,
                    extentOffset: plain.text.length,
                  );
                  kit.text.selection = plain.selection;
                case 1:
                  did = '$did, the caret elsewhere';
                  plain.selection = TextSelection.collapsed(offset: far());
                  kit.text.selection = plain.selection;
                default:
                  did = '$did, the text';
                  final before = plain.text;
                  outside();
                  final (:start, :removed, :inserted) = changeBetween(
                    before,
                    plain.text,
                    plain.selection.extentOffset,
                  );
                  final end = start + removed.length;
                  from = _Plain.shifted(from, start, end, inserted.length);
                  whole = _Plain.follow(whole, start, end, inserted.length);
              }
              await tester.pump(const Duration(milliseconds: 600));
              if (!system.waiting) whole = plain.selection;
              for (var key = random.nextInt(3); key >= 0; key--) {
                final typed = piece();
                final all = system.start + system.text.length - system.end;
                final cut = whole.end - whole.start > system.text.length - all;
                final stayed = whole == plain.selection;
                final stands =
                    from + system.text.length <= plain.text.length &&
                    plain.text.startsWith(system.text, from);
                final (start, end) = cut
                    ? (whole.start, whole.end)
                    : (from + system.start, from + system.end);
                final old = system.text;
                await system.type(typed);
                await tester.pump(const Duration(milliseconds: 600));
                final unclear =
                    kit.text.text == plain.text && _twice(plain.text, old);
                if (stands && (stayed || !cut) && !unclear) {
                  stayed
                      ? plain.put(start, end, typed)
                      : plain.cross(start, end, typed);
                  from = min(from, start);
                  whole = TextSelection.collapsed(offset: start + typed.length);
                }
                expect(kit.text.text, plain.text, reason: '$did at step $step');
                if (unclear || !stands || cut && !stayed) break;
                if (kit.text.selection == whole &&
                    system.end == system.text.length) {
                  plain.selection = whole;
                }
              }
            case 14 || 15:
              did = 'a composition the app crosses';
              final word = 'とうきょうとちよだく'.substring(0, 1 + random.nextInt(10));
              var at = plain.selection.start;
              plain.step();
              plain.type(word, step: false);
              await system.compose(word);
              await tester.pump(const Duration(milliseconds: 600));
              check('$did, begun at step $step');
              final end = at + word.length;
              final ends = random.nextBool()
                  ? [min(near(at), at), min(near(at), at)]
                  : [max(near(end), end), max(near(end), end)];
              ends.sort();
              final inserted = random.nextInt(3) == 0 ? '' : piece();
              final swapped = random.nextBool();
              final before = plain.text;
              plain.put(ends[0], ends[1], inserted, step: false);
              if (ends[1] <= at) at += inserted.length - ends[1] + ends[0];
              final value = TextEditingValue(
                text: plain.text,
                selection: TextSelection.collapsed(offset: at + word.length),
                composing: TextRange(start: at, end: at + word.length),
              );
              final change = changeBetween(
                before,
                plain.text,
                value.selection.extentOffset,
              );
              var from = _Plain.shifted(
                stretch.from,
                change.start,
                change.start + change.removed.length,
                change.inserted.length,
              );
              if (swapped) {
                plain.forget();
                kit.swap(value);
                await tester.pumpWidget(lineApp(kit.field(window: window)));
              } else {
                kit.text.value = value;
              }
              await tester.pump(const Duration(milliseconds: 600));
              var joins = !swapped;
              var composing = true;
              var ending = 0;
              var gone = 0;
              var revived = false;
              var strayed = false;
              for (var turn = random.nextInt(4); turn >= 0; turn--) {
                if (strayed || random.nextBool()) {
                  var late = false;
                  do {
                    late = gone > 0;
                    system.hear(1);
                    revived = ending > 0 && !system.marked.isCollapsed;
                    ending = max(0, ending - 1);
                    gone = max(0, gone - 1);
                  } while (late && !revived);
                  if (_twice(plain.text, system.text)) break;
                  from = plain.text.indexOf(system.text);
                }
                if (random.nextBool()) await tester.pump();
                final old = system.text;
                final stands = from >= 0 && plain.text.startsWith(old, from);
                final range = system.composing
                    ? system.marked
                    : TextRange(start: system.start, end: system.end);
                final typed = switch (random.nextInt(4)) {
                  0 => null,
                  1 => '',
                  _ => piece(),
                };
                composing =
                    typed != null && typed != '' && random.nextInt(3) == 0;
                final coming = system.coming;
                if (!composing) ending = coming;
                await switch (typed) {
                  null => system.confirm(),
                  '' => system.compose(''),
                  _ when composing => system.compose(typed),
                  _ => system.type(typed),
                };
                await tester.pump(const Duration(milliseconds: 600));
                strayed =
                    !stands ||
                    typed != null && revived ||
                    kit.text.text == plain.text && _twice(plain.text, old);
                revived = false;
                if (typed != null && !strayed) {
                  gone = coming;
                  plain.put(
                    from + range.start,
                    from + range.end,
                    typed,
                    step: !joins,
                  );
                }
                final now = kit.text.value;
                expect(now.text, plain.text, reason: '$did at step $step');
                joins = now.composing.isValid && !now.composing.isCollapsed;
                if (!composing) expect(joins, isFalse, reason: did);
              }
              system.hear();
              if (composing) await system.confirm();
              plain.selection = kit.text.selection;
              await tester.pump(const Duration(milliseconds: 600));
              check('$did at step $step');
              await tester.pump();
              await typing(2);
          }
          await tester.pump(const Duration(milliseconds: 600));
          check('$did at step $step');
          await tester.pump();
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
    final system = MacInput(tester);
    await kit.show(tester, lineApp(kit.field(window: 120)));
    system.hear();
    var typed = '';
    for (var key = 0; key < 1500; key++) {
      final next = String.fromCharCode(97 + key % 26);
      typed += next;
      await system.type(next);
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
    final system = MacInput(tester);
    await kit.show(tester, lineApp(kit.field(window: 120)));
    system.hear();
    final before = kit.text.text;
    kit.text.value = TextEditingValue(
      text: before.replaceRange(90, 95, ''),
      selection: const TextSelection.collapsed(offset: 6000),
    );
    await tester.pump();
    final now = kit.text.text;
    await system.type('x');
    await tester.pump();
    expect(kit.text.text, now);
    expect(system.waiting, isTrue);
    system.hear();
    await system.type('y');
    await tester.pump();
    expect(kit.text.text, now.replaceRange(6000, 6000, 'y'));
  });

  for (final (name, before, after) in [
    ('an empty text', '', ''),
    ('the start of a short text', '', ' the rest'),
    ('the middle of a short text', 'before ', ' after'),
    ('the end of a short text', 'abc', ''),
    ('the start of a long text', '', 'line of a file\n' * 6667),
    ('the middle of a long text', '漢字 and 😀\r\n' * 4167, 'שלום\n' * 10000),
    ('the end of a long text', 'line of a file\n' * 6667, ''),
  ]) {
    testWidgets('compositions of 1 to 60 characters at $name leave exactly '
        'what they show', (tester) async {
      final kit = LineKit('$before$after');
      final system = MacInput(tester);
      await kit.show(tester, lineApp(kit.field()));
      final kana = 'とうきょうとちよだくかすみがせき' * 4;
      final kanji = '東京都千代田区霞が関' * 6;

      void heard() {
        final had = (system.text, system.selection, system.marked);
        system.hear();
        final (text, selection, marked) = had;
        expect(system.text, text);
        expect(system.selection, selection);
        if (!marked.isCollapsed) expect(system.marked, marked);
      }

      Future<void> compose(String composed, {TextSelection? clause}) async {
        await system.compose(composed, clause: clause);
        expect(kit.text.text, '$before$composed$after');
        heard();
      }

      for (var length = 1; length <= 60; length++) {
        for (final (converted, confirmed) in [
          (kanji.substring(0, (length * 2 / 3).ceil()), true),
          (kanji.substring(0, min(60, length + 7)), true),
          (null, false),
          (null, true),
        ]) {
          kit.text.value = TextEditingValue(
            text: '$before$after',
            selection: TextSelection.collapsed(offset: before.length),
          );
          system.hear();
          for (var at = 1 + length % 3; at < length; at += 1 + length ~/ 8) {
            await compose(kana.substring(0, at));
          }
          await compose(kana.substring(0, length));
          var shown = kana.substring(0, length);
          if (converted != null) {
            final clause = TextSelection(
              baseOffset: 0,
              extentOffset: (converted.length / 2).ceil(),
            );
            await compose(converted, clause: clause);
            await compose(kana.substring(0, length));
            await compose(converted, clause: clause);
            shown = converted;
          }
          if (confirmed && length.isEven) {
            await system.confirm();
          } else if (confirmed) {
            await system.type(shown = '$shown.');
          } else {
            await compose('');
            shown = '';
          }
          expect(kit.text.text, '$before$shown$after');
          expect(kit.text.selection.extentOffset, before.length + shown.length);
          heard();
        }
      }
    });
  }

  for (final (name, caret) in [('start', 0), ('middle', 50000), ('end', -1)]) {
    for (final action in ['a jump', 'Select All', 'a change here', 'far']) {
      testWidgets('a key and a composition that crossed $action at the $name '
          'of a long text never change it elsewhere', (tester) async {
        final random = Random(caret);
        final text = mixed(random, 100000);
        final at = _edge(text, caret < 0 ? text.length : caret);
        final kit = LineKit(text);
        kit.text.selection = TextSelection.collapsed(offset: at);
        final system = MacInput(tester);
        await kit.show(tester, lineApp(kit.field()));
        system.hear();
        final all = TextSelection(baseOffset: 0, extentOffset: text.length);
        final away = _edge(text, at < 60000 ? 90000 : 10000);
        final selection = switch (action) {
          'a jump' => TextSelection.collapsed(offset: away),
          'Select All' => all,
          _ => kit.text.selection,
        };
        final (start, end) = switch (action) {
          'a change here' => (_edge(text, at - 9), _edge(text, at + 9)),
          'far' => (away, _edge(text, away + 9)),
          _ => (0, 0),
        };
        final now = text.replaceRange(start, end, '');
        final here = at >= end ? at - end + start : at;
        kit.text.value = TextEditingValue(
          text: now,
          selection: action == 'Select All' || action == 'a jump'
              ? selection
              : TextSelection.collapsed(offset: min(here, now.length)),
        );
        await tester.pump();

        var typed = '';
        Future<void> say(Future<void> reply, String shown) async {
          await reply;
          if (action != 'a change here') typed = shown;
          expect(kit.text.text, now.replaceRange(here, here, typed));
        }

        await say(system.type('x'), 'x');
        await say(system.compose('k'), 'xk');
        await say(system.compose('か' * 20), 'x${'か' * 20}');
        await say(system.compose('漢'), 'x漢');
        await say(system.confirm(), 'x漢');
        if (selection == all && name != 'end') {
          expect(kit.text.selection.start, 0);
          expect(kit.text.selection.end, kit.text.text.length);
        }
        system.hear();
        final last = kit.text.value;
        await system.type('y');
        expect(kit.text.text, last.replaced(last.selection, 'y').text);
      });
    }
  }

  for (final (name, end) in <(String, Future<void> Function(MacInput))>[
    ('confirmed', (system) => system.confirm()),
    ('converted', (system) => system.type('漢字')),
    ('cancelled', (system) => system.compose('')),
  ]) {
    testWidgets('a composition $name while the app changed its place is over, '
        'and the next key does not erase it', (tester) async {
      final kit = LineKit('one ');
      final system = MacInput(tester);
      await kit.show(tester, lineApp(kit.field()));
      system.hear();
      await system.compose('かんじ');
      kit.text.value = const TextEditingValue(
        text: '1 かんじ',
        selection: TextSelection.collapsed(offset: 5),
        composing: TextRange(start: 2, end: 5),
      );
      await tester.pump();
      await end(system);
      await tester.pump();
      expect(kit.text.text, '1 かんじ');
      expect(kit.text.value.composing, TextRange.empty);
      system.hear(1);
      expect(system.composing, isTrue);
      await system.type('x');
      await tester.pump();
      expect(kit.text.text, '1 かんじ');
      system.hear();
      expect(system.composing, isFalse);
      await system.type('y');
      expect(kit.text.text, '1 かんじy');
    });
  }

  testWidgets('a composition that ends over a selection it cannot replace is '
      'over', (tester) async {
    final text = 'line of a file\n' * 2000;
    final kit = LineKit(text);
    kit.text.selection = TextSelection(
      baseOffset: 0,
      extentOffset: text.length,
    );
    final system = MacInput(tester);
    await kit.show(tester, lineApp(kit.field(window: 120)));
    system.hear();
    kit.text.value = TextEditingValue(
      text: text,
      selection: const TextSelection.collapsed(offset: 20),
      composing: const TextRange(start: 15, end: 19),
    );
    await tester.pump();
    await system.type('x');
    expect(kit.text.text, text);
    expect(kit.text.value.composing, TextRange.empty);
    system.hear();
    await system.type('y');
    expect(kit.text.text, text.replaceRange(20, 20, 'y'));
  });

  testWidgets('a key and a converted word that crossed a new controller with '
      'a change elsewhere are kept', (tester) async {
    final far = [for (var line = 0; line < 500; line++) 'line $line\n'].join();
    final kit = LineKit('one $far');
    kit.text.selection = const TextSelection.collapsed(offset: 4);
    final system = MacInput(tester);
    await kit.show(tester, lineApp(kit.field(window: 120)));
    system.hear();
    await system.compose('かんじ');
    kit.swap(
      TextEditingValue(
        text: '${far}one かんじ$far',
        selection: TextSelection.collapsed(offset: far.length + 7),
        composing: TextRange(start: far.length + 4, end: far.length + 7),
      ),
    );
    await tester.pumpWidget(lineApp(kit.field(window: 120)));
    await system.type('漢字');
    await system.type('x');
    expect(kit.text.text, '${far}one 漢字x$far');
  });

  testWidgets(
    'a caret that came back does not make typing send the text back',
    (tester) async {
      final kit = LineKit('one two');
      kit.text.selection = const TextSelection.collapsed(offset: 3);
      final system = MacInput(tester);
      await kit.show(tester, lineApp(kit.field()));
      for (final hears in [true, false]) {
        for (final offset in [4, 3, 4, 3]) {
          kit.text.selection = TextSelection.collapsed(offset: offset);
          await tester.pump();
          if (hears) system.hear();
        }
        if (hears) await tester.pump();
        await system.type('a');
        await tester.pump();
        expect(system.waiting, !hears);
        system.hear();
        await tester.pump();
        for (final key in ['b', 'c', 'd']) {
          await system.type(key);
          await tester.pump();
          expect(system.waiting, isFalse, reason: key);
        }
        expect(system.text, kit.text.text);
        kit.text.selection = const TextSelection.collapsed(offset: 3);
        await tester.pump();
        system.hear();
        await tester.pump();
      }
      expect(kit.text.text, 'oneabcdabcd two');
    },
  );

  testWidgets('keys that outrun the answer to an unclear one leave the system '
      'and the text alike', (tester) async {
    final kit = LineKit('one two');
    kit.text.selection = const TextSelection.collapsed(offset: 3);
    final system = MacInput(tester);
    await kit.show(tester, lineApp(kit.field()));
    system.hear();
    for (final offset in [4, 3]) {
      kit.text.selection = TextSelection.collapsed(offset: offset);
      await tester.pump();
    }
    system.hear(1);
    for (final key in ['a', 'b', 'c']) {
      system.hear(1);
      await system.type(key);
      await tester.pump();
    }
    system.hear();
    expect(system.text, kit.text.text);
    expect(system.selection, kit.text.selection);
    await tester.pump();
    await system.type('d');
    expect(system.waiting, isFalse);
    expect(kit.text.text, system.text);
  });

  testWidgets('a key that crossed a jump between equal lines lands on its own '
      'line', (tester) async {
    final kit = LineKit('same\n' * 2000);
    kit.text.selection = const TextSelection.collapsed(offset: 2500);
    final system = MacInput(tester);
    await kit.show(tester, lineApp(kit.field(window: 120)));
    system.hear();
    kit.text.selection = const TextSelection.collapsed(offset: 7500);
    await tester.pump();
    await system.type('x');
    expect(kit.text.text.indexOf('x'), 2500);
    system.hear();
    await system.type('y');
    expect(kit.text.text.indexOf('y'), 7501);
  });

  testWidgets('keys typed while the system still reads older windows never '
      'land anywhere else', (tester) async {
    final random = Random(7);
    final before = mixed(random, 3000);
    final after = mixed(random, 3000);
    final kit = LineKit('$before$after');
    kit.text.selection = TextSelection.collapsed(offset: before.length);
    final system = MacInput(tester);
    await kit.show(tester, lineApp(kit.field(window: 120)));
    system.hear();
    var typed = '';
    var lost = 0;
    for (var key = 0; key < 1500; key++) {
      final next = String.fromCharCode(97 + key % 26);
      await system.type(next);
      if (kit.text.text == '$before$typed$after') {
        lost++;
      } else {
        typed += next;
      }
      expect(kit.text.text, '$before$typed$after', reason: 'key $key');
      if (random.nextInt(3) == 0) system.hear(1);
      if (random.nextInt(20) == 0) system.hear();
    }
    expect(lost, lessThan(300));
  });

  testWidgets('characters the system cannot take do not stop typing', (
    tester,
  ) async {
    final kit = LineKit('\uFEFFa\x00bc');
    final system = MacInput(tester);
    await kit.show(tester, lineApp(kit.field()));
    system.hear();
    await system.type('x');
    await system.type('y');
    expect(kit.text.text, '\uFEFFa\x00bcxy');
  });

  testWidgets('a composition confirmed as it stands ends its undo step', (
    tester,
  ) async {
    final kit = LineKit('');
    final system = MacInput(tester);
    await kit.show(tester, lineApp(kit.field()));
    system.hear();
    for (final word in ['一', '二', '三']) {
      await system.compose('k');
      await system.compose(word);
      await tester.pump(const Duration(seconds: 1));
      await system.confirm();
      await tester.pump(const Duration(seconds: 1));
    }
    expect(kit.text.text, '一二三');
    for (final left in ['一二', '一', '']) {
      await undo(tester);
      expect(kit.text.text, left);
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a whole text from a system without deltas lands in a field '
      'that has no caret yet', (tester) async {
    final kit = LineKit('');
    await kit.show(tester, lineApp(kit.field()));
    kit.text.value = TextEditingValue.empty;
    await tester.pump();
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(text: 'Follow up'),
    );
    expect(kit.text.text, 'Follow up');
  });

  testWidgets('typing in a read-only text keeps its selection', (tester) async {
    final kit = LineKit('one two');
    kit.text.selection = const TextSelection(baseOffset: 4, extentOffset: 7);
    final system = MacInput(tester);
    await kit.show(tester, lineApp(kit.field(readOnly: true)));
    system.hear();
    await system.type('x');
    await tester.pump();
    expect(kit.text.text, 'one two');
    expect(
      kit.text.selection,
      const TextSelection(baseOffset: 4, extentOffset: 7),
    );
    kit.text.selection = const TextSelection.collapsed(offset: 7);
    await tester.pump();
    system.hear();
    await system.type('x');
    await tester.pump();
    expect(kit.text.selection, const TextSelection.collapsed(offset: 7));
    system.hear();
    expect(system.text, 'one two');
  });
}
