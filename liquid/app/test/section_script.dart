import 'dart:math';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show CharacterRange, StringCharacters;
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'mac_input.dart';
import 'section_replay.dart';

typedef Spot = ({int para, int offset});

abstract class SectionStage() {
  StoredSection get stored;
  Iterable<BridgeParagraph> get shown;
  (Spot, Spot) get selection;
  void select(Spot base, Spot extent);
  void paste(String text);
  void toggleFold(int para);
  void toggleDone(int para);
  void load(List<BridgeParagraph> paragraphs);
  void quit();

  String get state {
    final (base, extent) = selection;
    return '${written(shown)}\n$base $extent';
  }
}

typedef Step = ({
  String name,
  Future<void> Function(WidgetTester tester, SectionStage stage, MacInput mac)
  run,
});

const _marks = [
  BridgeMark(kind: .bold),
  BridgeMark(kind: .italic),
  BridgeMark(kind: .code),
  BridgeMark(kind: .link, url: 'https://example.org/a'),
];

const _callouts = [
  null,
  null,
  BridgeCallout(kind: .note, id: 'a'),
  BridgeCallout(kind: .warning, id: 'b'),
];

const _words = [
  'one',
  'two words',
  'a',
  '',
  '👩‍👩‍👧 zoë',
  'soft\nbreak',
  'x **y',
];

T _one<T>(Random random, List<T> of) => of[random.nextInt(of.length)];

List<BridgeParagraph> randomParagraphs(Random random) => [
  for (var i = random.nextInt(5); i >= 0; i--)
    BridgeParagraph(
      id: 'p$i',
      style: _one(random, BridgeTextStyle.values),
      indent: random.nextInt(3) == 0 ? random.nextInt(3) : 0,
      callout: _one(random, _callouts),
      runs: [
        for (var j = random.nextInt(4); j > 0; j--)
          random.nextInt(8) == 0
              ? const BridgeRun(
                  text: '\u{fffc}',
                  marks: [BridgeMark(kind: .value, formula: '=1', shown: '1')],
                )
              : BridgeRun(
                  text: _one(random, _words),
                  marks: [
                    for (final mark in _marks)
                      if (random.nextInt(4) == 0) mark,
                  ],
                ),
      ],
    ),
];

Spot _spot(List<BridgeParagraph> shown, int para, int offset) {
  final at = para % shown.length;
  final text = shown[at].runs.map((run) => run.text).join();
  final cuts = [0];
  for (final part in text.characters) {
    cuts.add(cuts.last + part.length);
  }
  return (para: at, offset: cuts[offset % cuts.length]);
}

const _keys = [
  LogicalKeyboardKey.arrowLeft,
  LogicalKeyboardKey.arrowRight,
  LogicalKeyboardKey.arrowUp,
  LogicalKeyboardKey.arrowDown,
  LogicalKeyboardKey.backspace,
  LogicalKeyboardKey.delete,
  LogicalKeyboardKey.enter,
  LogicalKeyboardKey.tab,
];

const _commands = [
  LogicalKeyboardKey.keyB,
  LogicalKeyboardKey.keyI,
  LogicalKeyboardKey.keyE,
  LogicalKeyboardKey.backslash,
  LogicalKeyboardKey.keyA,
];

const _typed = [
  'a',
  'b ',
  ' ',
  '*',
  '**',
  '`',
  '~~',
  '# ',
  '- ',
  '[] ',
  '> ',
  '[!tip]',
  '🙂',
  'é',
];

const _pasted = [
  'word',
  'two\nlines',
  'end\n',
  'https://example.org/b',
  '\n\n',
];

const _composed = [
  ['に', 'にほ', '日本'],
  ['´', 'é'],
  ['ㅎ', '하', '한'],
];

Future<void> _press(
  WidgetTester tester,
  LogicalKeyboardKey key, {
  LogicalKeyboardKey? holding,
}) async {
  if (holding != null) await tester.sendKeyDownEvent(holding);
  await tester.sendKeyEvent(key);
  if (holding != null) await tester.sendKeyUpEvent(holding);
}

Step _select(Random random) {
  final at = [for (var i = 0; i < 4; i++) random.nextInt(1000)];
  final caret = random.nextInt(3) > 0;
  return (
    name: 'select $at $caret',
    run: (_, stage, _) async {
      final shown = [...stage.shown];
      final base = _spot(shown, at[0], at[1]);
      stage.select(base, caret ? base : _spot(shown, at[2], at[3]));
    },
  );
}

Step _outside(Random random) {
  final at = [for (var i = 0; i < 3; i++) random.nextInt(1000)];
  final style = _one(random, BridgeTextStyle.values);
  final how = random.nextInt(5);
  return (
    name: 'outside ${['insert', 'delete', 'style', 'split', 'join'][how]} $at',
    run: (_, stage, _) async {
      final stored = stage.stored;
      final paragraphs = stored.paragraphs;
      final (:para, :offset) = _spot(paragraphs, at[0], at[1]);
      int start(int para) {
        var units = 0;
        for (final BridgeParagraph(:runs) in paragraphs.take(para)) {
          units += 1 + runs.length;
        }
        return units;
      }

      final here = start(para) + 1 + offset;
      final end = start(para) + 1 + paragraphs[para].runs.length;
      BridgeSectionEdit edit(
        BridgeSectionEditKind kind,
        int at,
        int end, [
        String text = '',
      ]) => BridgeSectionEdit(
        kind: kind,
        at: at,
        end: end,
        text: text,
        style: style,
        marks: const [],
        level: 0,
      );
      switch (how) {
        case 0:
          stored.apply(edit(.insert, here, here, 'new '));
        case 1:
          stored.apply(edit(.splice, here, end));
        case 2:
          stored.apply(edit(.style, start(para), start(para)));
        case 3:
          stored.apply(edit(.split, here, here));
        case _ when para > 0:
          stored.apply(edit(.splice, start(para), start(para) + 1));
      }
    },
  );
}

String _textOf(BridgeParagraph paragraph) =>
    paragraph.runs.map((run) => run.text).join();

bool _between(String text, int offset) =>
    CharacterRange.at(text, offset).currentCharacters.isEmpty;

Step _elsewhere(Random random) {
  final steps = [for (var i = random.nextInt(3); i >= 0; i--) _outside(random)];
  return (
    name: steps.map((step) => step.name).join(' + '),
    run: (tester, stage, mac) async {
      Map<String, String> texts() => {
        for (final paragraph in stage.stored.paragraphs)
          paragraph.id: _textOf(paragraph),
      };
      final before = texts();
      final shown = [...stage.shown];
      final (_, (:para, :offset)) = stage.selection;
      final BridgeParagraph(:id) = shown[para];
      final text = _textOf(shown[para]);
      for (final step in steps) {
        await step.run(tester, stage, mac);
      }
      stage.load(stage.stored.paragraphs);
      final after = texts();
      final now = [...stage.shown];
      final (_, extent) = stage.selection;
      final into = now[extent.para].id;
      if (after[id] case final kept?) {
        final split = now.indexWhere((paragraph) => paragraph.id == id);
        expect(
          into == id || extent.para > split && !before.containsKey(into),
          isTrue,
          reason: 'the caret left $id for $into',
        );
        if (kept == before[id] && _between(text, offset)) {
          expect((into, extent.offset), (id, offset));
          expect(
            _textOf(now[extent.para]),
            startsWith(text.substring(0, offset)),
          );
        }
      }
    },
  );
}

Step _click(Random random) {
  final para = random.nextInt(1000);
  final fold = random.nextBool();
  return (
    name: '${fold ? 'fold' : 'check'} $para',
    run: (_, stage, _) async {
      final marked = [
        for (final (index, BridgeParagraph(:style)) in stage.shown.indexed)
          if (fold
              ? style == .toggle || style == .folded
              : style == .todo || style == .done)
            index,
      ];
      if (marked.isEmpty) return;
      final at = marked[para % marked.length];
      fold ? stage.toggleFold(at) : stage.toggleDone(at);
      _expectStored(stage);
    },
  );
}

void _expectStored(SectionStage stage) =>
    expect(written(stage.shown), written(stage.stored.paragraphs));

const _quit = (name: 'quit', run: _quits);

Future<void> _quits(WidgetTester _, SectionStage stage, MacInput _) async {
  stage.quit();
  _expectStored(stage);
}

Step _compose(Random random) {
  final steps = _one(random, _composed);
  final cancelled = random.nextInt(4) == 0;
  final during = switch (random.nextInt(6)) {
    0 || 1 => _elsewhere(random),
    2 => _click(random),
    3 => _quit,
    _ => null,
  };
  return (
    name: [
      'compose ${steps.last}',
      ?during?.name,
      if (cancelled) 'cancel',
    ].join(' '),
    run: (tester, stage, mac) async {
      final writes = stage.stored.writes;
      final (base, extent) = stage.selection;
      for (final (index, step) in steps.indexed) {
        mac.hear();
        await mac.compose(step);
        await tester.pump();
        if (index == 0 && during != null) {
          await during.run(tester, stage, mac);
          await tester.pump();
        }
      }
      mac.hear();
      if (cancelled) await mac.compose('');
      await mac.confirm();
      if (cancelled && base == extent && during == null) {
        expect(stage.stored.writes, writes);
      }
    },
  );
}

Step randomStep(Random random) {
  switch (random.nextInt(13)) {
    case 0 || 1:
      return _select(random);
    case 2 || 3 || 4:
      final key = _one(random, _keys);
      final shift = random.nextInt(4) == 0;
      return (
        name: '${shift ? '⇧' : ''}${key.keyLabel}',
        run: (tester, _, _) =>
            _press(tester, key, holding: shift ? .shift : null),
      );
    case 5:
      final key = _one(random, _commands);
      return (
        name: '⌘${key.keyLabel}',
        run: (tester, _, _) => _press(tester, key, holding: .meta),
      );
    case 6:
      final text = _one(random, _pasted);
      return (
        name: 'paste ${text.replaceAll('\n', '⏎')}',
        run: (_, stage, _) async => stage.paste(text),
      );
    case 7:
      return _click(random);
    case 8 || 9:
      return _compose(random);
    case 10:
      return _elsewhere(random);
    default:
      final text = _one(random, _typed);
      return (
        name: 'type $text',
        run: (_, _, mac) async {
          mac.hear();
          await mac.type(text);
        },
      );
  }
}
