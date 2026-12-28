import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_break.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_inline.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';
import 'package:liquid/src/workspace/css/css_shape.dart';
import 'package:liquid/src/workspace/css/css_value.dart';

import 'css_kit.dart';

const _texts = {
  'words': 'of row 12 after 3 changes, a line (of) well-known AV To length ',
  'spaces': '  office  fjord   waffle ',
  'tabs and lines': 'a\tb c\n  def\t\tgh \n',
  'marks': 'e\u0301 \u0301x o\u0308 \u200dy z\u200b w\u00a0v \u00ad-\u00adk',
  'emoji': 'a 👩‍👩‍👧 b 🇦🇹🇩🇪 1️⃣ 2 x👍🏽 y',
  'Hangul': '한국어 문장 \u1100\u1161\u11a8 abc 한 글',
  'ideographs': '漢字、「仮名」 abc 混じり。 文',
  'both ways': 'abc אבג (def) 12 السلام عليكم 34 xyz',
  'Hindi': 'नमस्ते क्षि abc र्क ',
};

const _styles = <String, Json>{
  'usual': {},
  'spaced': {'letter-spacing': 1.3, 'word-spacing': 3.7},
  'tight': {'letter-spacing': -1.25, 'font-weight': 700},
  'overlapping': {'word-spacing': -15},
  'kept': {'white-space': 'pre-wrap'},
  'break-all': {'word-break': 'break-all'},
  'anywhere': {'line-break': 'anywhere'},
  'zoomed': {'zoom': 1.37, 'font-size': 14.7},
  'from the right': {'direction': 'rtl'},
  'upright': {'writing-mode': 'vertical-rl'},
};

void main() {
  for (final MapEntry(key: name, value: text) in _texts.entries) {
    test('$name break and measure alike in passing and alone', () {
      for (final MapEntry(key: way, value: style) in _styles.entries) {
        final ink = AppInk(fonts: const CssFonts(), images: (_) => null);
        final scene = Scene(ink)
          ..update({
            ...el('p', 0, 0, [text]),
            'css': {
              'styles': [
                {'display': 'block', 'font-size': 13, ...style},
              ],
            },
          });
        addTearDown(scene.dispose);
        final box = scene.root!.all.firstWhere((box) => box.isText);
        final piece = box.pieces!.single;
        final units = unitsOf(box.pieces!, TextShaper(ink), box.parent!.style);
        final shaped = TextShaper(ink).shape(piece.text, piece.style);
        final by = (
          all: way == 'break-all',
          any: way == 'anywhere',
          keep: false,
          strict: false,
          chinese: false,
        );
        final codes = piece.text.runes.toList();
        final inside = insideLetters(codes);
        final ends = {for (final unit in units) unit.to: unit.ends};
        var at = 0;
        for (final (index, code) in codes.indexed) {
          final before = index == 0 ? 0 : codes[index - 1];
          final set = {0x09, 0x0a, 0xad}.intersection({before, code});
          if (index > 0 && set.isEmpty) {
            expect(
              ends[at] ?? false,
              !inside.contains(index) && breaksAt(codes, index, by: by),
              reason: '$way at $at',
            );
          }
          at += code > 0xffff ? 2 : 1;
        }
        for (final unit in units) {
          if (unit.tab || unit.forced) continue;
          final own = piece.text.substring(unit.from, unit.to);
          final word = own.replaceFirst(RegExp(r'[ \t]+$'), '');
          final solid = unit.from + word.length;
          expect(
            (unit.width, unit.space),
            (shaped.between(unit.from, solid), shaped.between(solid, unit.to)),
            reason: '$way: "$own"',
          );
        }
      }
    });
  }
}
