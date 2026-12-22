import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/citation_text.dart';
import 'package:liquid/src/agent/key_pastes.dart';
import 'package:liquid/src/agent/rich_text/markdown_lines.dart';
import 'package:liquid/src/agent/rich_text/rich_field.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/editing/line_history.dart';
import 'package:liquid/src/editing/lines.dart';
import 'package:liquid/src/session/assistant_citation.dart';
import 'package:liquid/src/session/pasted_keys.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'fake_backend.dart';
import 'pasted_keys_kit.dart';

const _keys = {
  '⌫': LogicalKeyboardKey.backspace,
  '⌦': LogicalKeyboardKey.delete,
  '⇥': LogicalKeyboardKey.tab,
  '←': LogicalKeyboardKey.arrowLeft,
  '→': LogicalKeyboardKey.arrowRight,
  '↑': LogicalKeyboardKey.arrowUp,
  '↓': LogicalKeyboardKey.arrowDown,
};
const _marks = {
  'ⓑ': LogicalKeyboardKey.keyB,
  'ⓘ': LogicalKeyboardKey.keyI,
  'ⓔ': LogicalKeyboardKey.keyE,
};

class _Bench {
  _Bench(this.tester);

  final WidgetTester tester;
  final focus = FocusNode();
  final field = GlobalKey<RichFieldState>();
  var history = LineHistory(together: const Duration(seconds: 1), byKind: true);
  late CitationText text;
  final found = <PastedKey>[];
  late final keys = PromptFormatter(
    onKeys: found.addAll,
    fillSecret: (_) => false,
  );

  Future<void> show(String marked) async {
    text = CitationText.fromValue(_valueOf(marked), onOpen: (_) {});
    final shown = text;
    addTearDown(shown.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Scaffold(
          body: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 500,
              height: 400,
              child: Focus(
                canRequestFocus: false,
                onKeyEvent: (_, event) =>
                    field.currentState?.key(event) ?? false
                    ? KeyEventResult.handled
                    : KeyEventResult.ignored,
                child: RichField(
                  key: field,
                  controller: text,
                  focusNode: focus,
                  keys: keys,
                  history: history,
                  chip: (chip, _, {required leads}) => Text('<${chip.value}>'),
                  isSkill: (name) => name == 'review',
                  style: const TextStyle(fontSize: 14, height: 1.5),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    focus.requestFocus();
    await tester.pump();
    await tester.pump();
  }

  Future<void> send(TextEditingValue value) async {
    tester.testTextInput.updateEditingValue(value);
    await tester.pump();
  }

  Future<void> insert(String typed) {
    final TextEditingValue(:text, :selection) = this.text.value;
    return send(
      TextEditingValue(
        text: selection.textBefore(text) + typed + selection.textAfter(text),
        selection: TextSelection.collapsed(
          offset: selection.start + typed.length,
        ),
      ),
    );
  }

  Future<void> chord(LogicalKeyboardKey key, {bool shift = false}) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(key);
    if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pump();
  }

  Future<void> type(String script) async {
    for (final char in script.characters) {
      if (_keys[char] case final key?) {
        await tester.sendKeyEvent(key);
      } else if (_marks[char] case final key?) {
        await chord(key);
      } else if (char == '⇤') {
        await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      } else {
        await insert(char);
      }
      await tester.pump();
    }
  }

  Future<void> paste(String plain, {String? html, bool asPlain = false}) async {
    final read = readClipboard;
    addTearDown(() => readClipboard = read);
    readClipboard = () async => Pasted(text: plain, html: html);
    Future<void> invoke() async => await (Actions.invoke(
      focus.context!,
      const PasteTextIntent(SelectionChangedCause.keyboard),
    ) as Future<void>?);
    if (asPlain) {
      const held = [LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.shiftLeft];
      for (final key in held) {
        await tester.sendKeyDownEvent(key);
      }
      keys.pastesPlain(
        const KeyDownEvent(
          physicalKey: PhysicalKeyboardKey.keyV,
          logicalKey: LogicalKeyboardKey.keyV,
          timeStamp: Duration.zero,
        ),
      );
      for (final key in held) {
        await tester.sendKeyUpEvent(key);
      }
    } else {
      await invoke();
    }
    await tester.pump();
  }

  String get marked {
    final TextEditingValue(:text, :selection) = this.text.value;
    return selection.isCollapsed
        ? text.replaceRange(selection.start, selection.start, '|')
        : '${selection.textBefore(text)}[${selection.textInside(text)}]'
              '${selection.textAfter(text)}';
  }

  List<String> get shown {
    final lines = <String>[];
    void visit(Element element) {
      if (element.widget case final RichText line) {
        lines.add(line.text.toPlainText(includePlaceholders: false));
      }
      element.visitChildren(visit);
    }

    tester.element(find.byType(LineField)).visitChildren(visit);
    return lines;
  }
}

TextEditingValue _valueOf(String marked) {
  final open = marked.indexOf('⟦');
  if (open >= 0) {
    final close = marked.indexOf('⟧') - 1;
    return TextEditingValue(
      text: marked.replaceAll(RegExp('[⟦⟧]'), ''),
      selection: TextSelection(baseOffset: open, extentOffset: close),
    );
  }
  final caret = marked.indexOf('|');
  return TextEditingValue(
    text: marked.replaceFirst('|', ''),
    selection: TextSelection.collapsed(
      offset: caret < 0 ? marked.length : caret,
    ),
  );
}

typedef _Shown = ({String raw, int lead, (int, (String, String))? block});

(String, List<int>) _written(List<_Shown> lines) {
  final text = StringBuffer();
  final starts = <int>[];
  for (final (at, line) in lines.indexed) {
    final block = line.block;
    if (at > 0) text.write('\n');
    if (block != null && (at == 0 || lines[at - 1].block != block)) {
      text.write('${block.$2.$1}\n');
    }
    starts.add(text.length);
    text.write(line.raw);
    if (block != null &&
        (at + 1 == lines.length || lines[at + 1].block != block)) {
      text.write('\n${block.$2.$2}');
    }
  }
  return ('$text', starts);
}

void main() {
  void cases(
    String name,
    List<(String start, String typed, String expected)> all,
  ) => testWidgets(name, (tester) async {
    final bench = _Bench(tester);
    addTearDown(bench.focus.dispose);
    final wrong = <String>[];
    for (final (start, typed, expected) in all) {
      bench.history = LineHistory();
      await bench.show(start);
      await bench.type(typed);
      if (bench.marked != expected) {
        wrong.add(
          '"$start" + "$typed"\n  want "$expected"\n  got  "${bench.marked}"',
        );
      }
      await tester.pump(const Duration(seconds: 1));
    }
    expect(wrong, isEmpty, reason: wrong.join('\n'));
  });

  cases('typing is written as typed, with what a list or a block needs', [
    ('', '* one\ntwo\n\nthree', '* one\n* two\n\nthree|'),
    ('', '- one\ntwo', '- one\n- two|'),
    ('', '- [x] done\nnext', '- [x] done\n- [ ] next|'),
    ('', '1. one\ntwo\n', '1. one\n2. two\n3. |'),
    ('text', '\n2. b', 'text\n\n2. b|'),
    ('text', '\n1. b', 'text\n1. b|'),
    ('', '> one\ntwo\n\nend', '> one\n> two\n\nend|'),
    ('', '# Title\ntext', '# Title\ntext|'),
    ('', '--- x', '---\n x|'),
    ('text', '\n---', 'text\n\n---\n|'),
    ('', '```ts\nlet a\n', '```ts\nlet a\n|\n```'),
    ('', '```dart x', '```dart\nx|\n```'),
    ('', '**bold** and *soft*', '**bold** and *soft*|'),
    ('clean _build and node', '_', 'clean _build and node_|'),
    ('|existing', '- ', '- |existing'),
    ('|existing', '4. ', '4. |existing'),
    ('', 'a - b', 'a - b|'),
    ('', '-x', '-x|'),
    ('- a\n- |\n- b', 'x', '- a\n- x|\n- b'),
  ]);

  cases('Enter continues, splits and leaves', [
    ('- a\n- |', '\n', '- a\n|'),
    ('- a\n  - |', '\n', '- a\n- |'),
    ('9. Bu|ild\n   - Test', '\n', '9. Bu\n10. |ild\n    - Test'),
    ('> a\n> |', '\n', '> a\n|'),
    ('**bo|ld** after', '\n', '**bo**\n|**ld** after'),
    ('- **bo|ld** after', '\n', '- **bo**\n- |**ld** after'),
    ('', '`Test`\nf', '`Test`\nf|'),
    ('', '**Test**\nf', '**Test**\nf|'),
    ('', '**Test**ⓑ\nf', '**Test**\n**f|**'),
    ('```\n  a|\n```', '\nb', '```\n  a\n  b|\n```'),
    ('```\na|\n```', '\n\n\nb', '```\na\n```\nb|'),
    ('```\na|', '\n```\nb', '```\na\n```\nb|'),
    ('# Ti|tle', '\n', '# Ti\n|tle'),
  ]);

  cases('Backspace and Delete take back blocks, not their marks', [
    ('', '+ ⌫', '+ |'),
    ('', '1. ⌫x', '1. x|'),
    ('# |Title', '⌫', '|Title'),
    ('> |quote', '⌫', '|quote'),
    ('1. a\n2. |b\n3. c', '⌫', '1. a\n\n|b\n\n3. c'),
    ('1. |a\n2. b\n3. c', '⌫', '|a\n\n2. b\n3. c'),
    ('- a\n- |b', '⌫', '- a\n\n|b'),
    (
      '9. a\n   - x\n   - |y\n   - z\n     - deep',
      '⌫',
      '9. a\n   - x\n10. |y\n    - z\n      - deep',
    ),
    ('1. a\n\n|b', '⌫', '1. a|b'),
    ('p\n```ts\n|l1\n```', '⌫', 'p\n|l1'),
    ('- a|\n- b', '⌦', '- a|b'),
    ('a|\n---\nb', '⌦', 'a|\nb'),
    ('a\n---\n|b', '⌫', 'a\n|b'),
    ('**b|** x', '⌫', '| x'),
    ('**|bold** after', '⌫⌫', '|bold** after'),
    ('`code|`', '→⌫', '`code|'),
  ]);

  cases('Tab nests and never leaves a list or a block', [
    ('- a\n- b|', '⇥', '- a\n  - b|'),
    ('- a\n  - b|', '⇤', '- a\n- b|'),
    ('- a|', '⇥', '- a|'),
    ('1. a\n   - b|\n   - c\n2. d', '⇤', '1. a\n2. b|\n   - c\n3. d'),
    ('```\na|\n```', '⇥b', '```\na  b|\n```'),
    ('```\n    a|\n```', '⇤', '```\n  a|\n```'),
  ]);

  cases('marks are put around what is chosen or typed next', [
    ('ship it', ' ⓘnowⓘ done', 'ship it *now* done|'),
    ('⟦word⟧ x', 'ⓑ', '**[word]** x'),
    ('**⟦word⟧** x', 'ⓑ', '[word] x'),
    ('a ⟦b⟧', 'ⓔ', 'a `[b]`'),
    ('⟦word⟧', '*', '*[word]*'),
    ('⟦word⟧', '(', '([word])'),
    ('⟦word⟧', 'x', 'x|'),
  ]);

  testWidgets('what is pasted goes into the list, block or line it is put in', (
    tester,
  ) async {
    final bench = _Bench(tester);
    addTearDown(bench.focus.dispose);
    final wrong = <String>[];
    for (final (start, pasted, expected) in [
      (
        '- test\n- |\n- test',
        '- a\n- b\n- c',
        '- test\n- a\n- b\n- c|\n- test',
      ),
      ('- test\n- |\n- test', '- a\n- b\n', '- test\n- a\n- b\n- |\n- test'),
      ('- test\n- |\n- test', 'One.\nTwo.', '- test\n- One.\n- Two.|\n- test'),
      (
        '8. x\n9. |\n10. y\n    - z',
        '1. a\n2. b\n   - c',
        '8. x\n9. a\n10. b\n    - c|\n11. y\n    - z',
      ),
      ('- verbose\n- |-help', '-', '- verbose\n- -|-help'),
      ('1. Intro\n2. |May', '2026. ', '1. Intro\n2. 2026. |May'),
      ('before |after', 'foo\nbar', 'before foo\nbar|after'),
      ('```\n|\n```', '- a\n- **b**', '```\n- a\n- **b**|\n```'),
      ('', 'signal = (7 * 2**3 * 5)**4', 'signal = (7 * 2**3 * 5)**4|'),
      ('', '\uFEFFa\r\nb', 'a\nb|'),
      ('see|', r'$review', r'see $review |'),
    ]) {
      await bench.show(start);
      await bench.paste(pasted);
      if (bench.marked != expected) {
        wrong.add(
          '"$start" + "$pasted"\n  want "$expected"\n  got  "${bench.marked}"',
        );
      }
      await bench.chord(LogicalKeyboardKey.keyZ);
      expect(bench.text.text, start.replaceFirst('|', ''));
    }
    expect(wrong, isEmpty, reason: wrong.join('\n'));

    await bench.show('');
    await bench.paste(
      'Read the docs.',
      html: 'Read <a href="https://a.example/x">the docs</a>.',
    );
    expect(bench.text.text, 'Read [the docs](https://a.example/x).');
    await bench.show('- |');
    await bench.paste('- a\n- b', asPlain: true);
    expect(bench.text.text, '- - a\n- b');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('an item is drawn further in than the one it belongs to', (
    tester,
  ) async {
    final bench = _Bench(tester);
    addTearDown(bench.focus.dispose);
    await bench.show('- [ ] a\n  - b\n    - [x] c\n      - d\n- e|');
    double left(int line) {
      final field = tester.state<LineFieldState>(find.byType(LineField));
      final end = field.lines.endOf(line);
      return field.rectAt(end - 1)!.left;
    }

    expect(left(1), greaterThan(left(0) + 10));
    expect(left(2), greaterThan(left(1) + 10));
    expect(left(3), greaterThan(left(2) + 10));
    expect(left(4), closeTo(left(0), 1));
  });

  testWidgets('marks are hidden until the caret is beside them', (
    tester,
  ) async {
    final bench = _Bench(tester);
    addTearDown(bench.focus.dispose);
    await bench.show('**bold** and `code`\n# Title\n- one\n[a](https://b.c)|');
    expect(bench.shown, containsAllInOrder(['bold and code', 'Title', '•']));
    expect(bench.shown, contains('[a](https://b.c)'));
    bench.text.selection = const TextSelection.collapsed(offset: 4);
    await tester.pump();
    expect(bench.shown, contains('**bold** and code'));
  });

  testWidgets('composed text waits for its end before it becomes a block, and '
      'a dead key leaves marks as they are', (tester) async {
    final bench = _Bench(tester);
    addTearDown(bench.focus.dispose);
    await bench.show('');
    TextEditingValue composed(String text, int from) => TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
      composing: TextRange(start: from, end: text.length),
    );
    await bench.send(composed('- に', 0));
    await bench.send(composed('- 日本', 0));
    expect(bench.shown, contains('- 日本'));
    await bench.send(composed('- 日本', 0).copyWith(composing: TextRange.empty));
    expect((bench.shown.contains('日本'), bench.text.text), (true, '- 日本'));

    await bench.show('**bo|ld**');
    await bench.send(
      const TextEditingValue(
        text: '**bo¨ld**',
        selection: TextSelection.collapsed(offset: 5),
        composing: TextRange(start: 4, end: 5),
      ),
    );
    await bench.send(
      const TextEditingValue(
        text: '**boöld**',
        selection: TextSelection.collapsed(offset: 5),
      ),
    );
    expect(bench.marked, '**boö|ld**');
  });

  testWidgets('a step back is typing, deleting or a paste, and stays with its '
      'draft', (tester) async {
    final bench = _Bench(tester);
    addTearDown(bench.focus.dispose);
    await bench.show('');
    await bench.type('* a⌫⌫');
    await bench.paste('one\ntwo');
    Future<void> undo() => bench.chord(LogicalKeyboardKey.keyZ);
    final kept = bench.text.text;
    await undo();
    expect(bench.text.text, '');
    await undo();
    expect(bench.text.text, '* a');
    final (history, text) = (bench.history, bench.text.text);
    bench.history = LineHistory();
    await bench.show('other');
    await undo();
    expect(bench.text.text, 'other');
    bench.history = history;
    await bench.show(text);
    await bench.chord(LogicalKeyboardKey.keyZ, shift: true);
    await bench.chord(LogicalKeyboardKey.keyZ, shift: true);
    expect(bench.text.text, kept);
    await bench.show('changed elsewhere');
    await undo();
    expect(bench.text.text, 'changed elsewhere');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a key is taken out of what comes in before a list, a quote or '
      'code gets it, however it comes in', (tester) async {
    final bench = _Bench(tester);
    addTearDown(bench.focus.dispose);
    final key = fakeKey();
    final wrong = <String>[];
    for (final (way, enter) in [
      ('paste', bench.paste),
      ('input method', bench.insert),
      (
        'composing',
        (String text) async {
          final before = bench.text.value;
          final at = before.selection.start;
          TextEditingValue composed(String text, {required bool ended}) =>
              TextEditingValue(
                text: before.text.replaceRange(at, at, text),
                selection: TextSelection.collapsed(offset: at + text.length),
                composing: ended
                    ? TextRange.empty
                    : TextRange(start: at, end: at + text.length),
              );
          await bench.send(composed(text[0], ended: false));
          await bench.send(composed(text, ended: true));
        },
      ),
    ]) {
      for (final place in [
        '|',
        'word |',
        '- |',
        '1. one\n2. |',
        '- [ ] |',
        '> |',
        '# |',
        '```\n|\n```',
      ]) {
        for (final (pasted, rest, name) in [
          (key, '', 'GITHUB_TOKEN'),
          ('Use this:\n$key', 'Use this:\n', 'GITHUB_TOKEN'),
          ('Use this:\nMY_KEY=$key\nnow', 'Use this:\nnow', 'MY_KEY'),
          ('export MY_KEY="$key"\n- then', '- then', 'MY_KEY'),
          ('- one\n  $key  \n- two', '- one\n- two', 'GITHUB_TOKEN'),
          ('Use this:\r\n$key\r\nnow', 'Use this:\r\nnow', 'GITHUB_TOKEN'),
        ]) {
          bench.found.clear();
          await bench.show(place);
          if (rest.isNotEmpty) await enter(rest);
          final expected = bench.marked;
          await bench.show(place);
          await enter(pasted);
          final found = [for (final key in bench.found) (key.name, key.value)];
          if (bench.marked != expected ||
              found.length != 1 ||
              found.single != (name, key)) {
            wrong.add('$way into "$place": ${pasted.replaceAll(key, 'KEY')}');
          }
        }
      }
    }
    expect(wrong, isEmpty, reason: wrong.join('\n'));
    bench.found.clear();
    await bench.show('- |');
    await bench.paste('Use this:\n$key', asPlain: true);
    expect(bench.marked, '- Use this:\n$key|');
    expect(bench.found, isEmpty);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('an edit keeps the characters a line does not draw', (
    tester,
  ) async {
    final bench = _Bench(tester);
    addTearDown(bench.focus.dispose);
    Future<void> check(
      String start,
      Future<void> Function() edit,
      String expected,
    ) async {
      await bench.show(start);
      await edit();
      expect(bench.text.text, expected);
    }

    Future<void> type(String script) => bench.type(script);
    const odd = 'a\u2028b\x0bc\x85d';
    await check('⟦$odd⟧', () => type('ⓑ'), '**$odd**');
    await check('⟦**$odd**⟧', () => type('ⓑ'), odd);
    await check('$odd |', () => type('ⓑx'), '$odd **x**');
    await check('# |$odd', () => type('⌫'), odd);
    await check('- |$odd', () => type('⌫'), odd);
    await check(
      '```\n⟦$odd\nx⟧\n```',
      () => type('⇥'),
      '```\n  $odd\n  x\n```',
    );
    await check(
      '```\n  ⟦$odd\n  x⟧\n```',
      () => type('⇤'),
      '```\n$odd\nx\n```',
    );
    await check('$odd ⟦**b**⟧', () => type('⌫'), '$odd ');
    await check('⟦$odd⟧', () => type('('), '($odd)');
    await check('- $odd|', () => type('\n'), '- $odd\n- ');
    await check('- a\r\n- ⟦b⟧\r\nc', () => type('ⓑ'), '- a\r\n- **b**\r\nc');
    await check('⟦one⟧\r\nc', () => type('ⓑ'), '**one**\r\nc');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('text, lines and steps back follow a plain string, with quotes '
      'and secured keys in prose and in code', (tester) async {
    final citation = assistantCitationLink(
      const AssistantCitation(
        environmentId: fakeEnvironment,
        threadId: 'thread-1',
        messageId: '1',
        text: 'Use the cache',
        start: 0,
        end: 13,
        prefix: '',
        suffix: '',
      ),
    );
    final secured = securedKeyReference('GITHUB_TOKEN', keyFile(1));
    final part = 'one$citation two\nthree $secured four\nfive';
    final start = '$part\n\n```\n$part\n```\n\n$part';
    for (var seed = 0; seed < 12; seed++) {
      final random = Random(seed);
      final bench = _Bench(tester)..history = LineHistory();
      addTearDown(bench.focus.dispose);
      await bench.show(start);
      final field = tester.state<LineFieldState>(find.byType(LineField));
      final states = [start];
      var at = 0;
      for (var step = 0; step < 40; step++) {
        final text = states[at];
        final reason = 'seed $seed, step $step';
        final change = random.nextInt(8);
        if (change < 2) {
          final back = change == 0;
          await bench.chord(LogicalKeyboardKey.keyZ, shift: !back);
          at = (at + (back ? -1 : 1)).clamp(0, states.length - 1);
        } else {
          final tokens = promptTokensIn(text);
          bool splits(int offset) =>
              tokens.any(
                (token) => token.start < offset && offset < token.end,
              ) ||
              offset < text.length && text.codeUnitAt(offset) >> 10 == 0x37;
          final code = [
            for (final match in RegExp('```').allMatches(text)) match.start,
          ];
          final areas = [
            (0, code[0] - 2),
            (code[0] + 4, code[1] - 1),
            (code[1] + 5, text.length),
          ];
          final (from, to) = areas[random.nextInt(3)];
          int place() {
            while (true) {
              final offset = from + random.nextInt(to - from + 1);
              if (!splits(offset)) return offset;
            }
          }

          final (one, other) = (place(), place());
          final caret = min(one, other);
          final chosen = change == 2 ? max(one, other) : caret;
          bench.text.selection = TextSelection(
            baseOffset: caret,
            extentOffset: chosen,
          );
          await tester.pump();
          var (first, last, typed) = (caret, chosen, '');
          if (change < 5) {
            typed = ['a', '\n', 'é', '👍'][random.nextInt(4)];
            final wholeLines =
                last > first &&
                text.codeUnitAt(last - 1) == 0x0a &&
                (first == 0 || text.codeUnitAt(first - 1) == 0x0a);
            if (typed != '\n' && wholeLines) last--;
            await (typed == '\n' && from == code[0] + 4
                ? bench.paste(typed)
                : bench.insert(typed));
          } else {
            final forward = change == 5;
            if (forward ? caret == to : caret == from) continue;
            final units = forward
                ? text.substring(caret).characters.first.length
                : text.substring(0, caret).characters.last.length;
            forward ? last += units : first -= units;
            await bench.type(forward ? '⌦' : '⌫');
          }
          for (final token in tokens) {
            if (first < token.end && last > token.start) {
              first = min(first, token.start);
              last = max(last, token.end);
            }
          }
          final next = text.replaceRange(first, last, typed);
          if (next != text) {
            states
              ..length = at + 1
              ..add(next);
            at++;
          }
        }
        expect(bench.text.text, states[at], reason: reason);
        final lines = Lines(states[at]);
        expect(field.lines.text, lines.text, reason: reason);
        expect(
          [for (var i = 0; i < field.lines.count; i++) field.lines.startOf(i)],
          [for (var i = 0; i < lines.count; i++) lines.startOf(i)],
          reason: reason,
        );
        await tester.pump(const Duration(seconds: 1));
      }
      await tester.pumpWidget(const SizedBox());
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets(
    'replacing or deleting whole visible lines leaves the Markdown of '
    'every other line as it is, however the selection ends',
    (tester) async {
      final bench = _Bench(tester);
      addTearDown(bench.focus.dispose);
      const kinds = [
        '',
        'text',
        '# Title',
        '> quote',
        '- item',
        '- [x] done',
        '  - nested',
        '1. first',
        '---',
        '```\na\n```',
        '```dart\nb\n\nc\n```',
        '~~~\n- d\ne\n~~~',
      ];
      final wrong = <String>{};
      for (var seed = 0; seed < 600; seed++) {
        final random = Random(seed);
        final lines = <_Shown>[];
        for (var part = random.nextInt(4) + 2; part > 0; part--) {
          final rows = kinds[random.nextInt(kinds.length)].split('\n');
          final fences = rows.length == 1 ? null : (rows.first, rows.last);
          final block = fences == null ? null : (part, fences);
          for (final raw
              in block == null ? rows : rows.sublist(1, rows.length - 1)) {
            lines.add((
              raw: raw,
              lead: block == null ? MarkdownLine.of(raw).lead : 0,
              block: block,
            ));
          }
        }
        final (text, starts) = _written(lines);
        final first = random.nextInt(lines.length);
        final last = first + random.nextInt(min(3, lines.length - first));
        final start = starts[first] + lines[first].lead;
        final close = starts[last] + lines[last].raw.length;
        final end = [
          close,
          if (last + 1 < lines.length) ...[
            close + 1,
            starts[last + 1] + lines[last + 1].lead,
          ],
        ][random.nextInt(last + 1 < lines.length ? 3 : 1)];
        if (start == end) continue;
        final typed = random.nextBool() ? 'X' : '';
        final kept = (
          raw: lines[first].raw.substring(0, lines[first].lead) + typed,
          lead: lines[first].lead,
          block: lines[first].block,
        );
        const blank = (raw: '', lead: 0, block: null);
        final above = lines.sublist(0, first);
        final apart = above.isNotEmpty && above.last.raw.isEmpty;
        final atStart = end == starts[last] + lines[last].lead;
        final right = {
          for (final below in [
            lines.sublist(last + 1),
            if (last > first && atStart) lines.sublist(last),
          ]) ...[
            _written([...above, kept, ...below]).$1,
            if (typed.isEmpty) _written([...above, ...below]).$1,
            if (typed.isEmpty && apart)
              _written([...above.sublist(0, first - 1), kept, ...below]).$1,
            if (lines[first].raw.isEmpty)
              _written([...above, blank, kept, ...below]).$1,
          ],
        };
        final marked = text.replaceRange(
          start,
          end,
          '⟦${text.substring(start, end)}⟧',
        );
        bench.history = LineHistory();
        await bench.show(marked);
        await bench.type(typed.isEmpty ? '⌫' : typed);
        final got = bench.text.text;
        if (!right.contains(got)) {
          wrong.add(
            [
              '$seed $marked + "$typed"',
              'want ${right.first}',
              'got $got',
            ].join('   ').replaceAll('\n', '⏎'),
          );
        }
        await tester.pump(const Duration(seconds: 1));
      }
      expect(
        wrong,
        isEmpty,
        reason: '${wrong.length}:\n${wrong.take(20).join('\n')}',
      );
    },
  );

  testWidgets('a key in a prompt of 2,000 lines draws one line', (
    tester,
  ) async {
    final bench = _Bench(tester);
    addTearDown(bench.focus.dispose);
    const block = [
      '## Part',
      'Some **bold** text with `code`, @lib/main.dart and \$review here.',
      '- one',
      '  - [x] two',
      '1. three',
      '> quoted *text*',
      '```dart',
      'final a = 1;',
      '```',
      '',
    ];
    final text = [for (var at = 0; at < 200; at++) ...block].join('\n');
    final caret = text.indexOf('Some', text.length ~/ 2) + 4;
    await bench.show(text.replaceRange(caret, caret, '|'));
    for (var at = 0; at < 3; at++) {
      await bench.insert('x');
    }
    await tester.pumpAndSettle();
    final field = tester.state<LineFieldState>(find.byType(LineField));
    field.linesLaidOut = 0;
    for (var at = 0; at < 50; at++) {
      await bench.insert('x');
    }
    expect(field.linesLaidOut, 50);
  });
}
