import 'dart:math' as math;

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_shape.dart';
import 'package:liquid/src/workspace/css/css_standing.dart';
import 'package:liquid/src/workspace/css/css_style.dart';

import 'css_kit.dart';

void main() {
  Standing shaped(String text) {
    final ink = AppInk(fonts: const CssFonts(), images: (_) => null);
    final style = CssStyle(const {
      'writing-mode': 'vertical-rl',
      'font-size': 10,
    });
    return TextShaper(ink).shape(text, style) as Standing;
  }

  test('a part of upright text is as wide as the runs it covers', () {
    const text = '日本 abc語\u1100\u1100\u1100e\u0301f「二」 🇦🇹x 縦';
    final standing = shaped(text);
    expect(standing.runs.length, greaterThan(8));
    for (var from = 0; from <= text.length; from++) {
      for (var to = from; to <= text.length; to++) {
        var wide = 0.0;
        for (final run in standing.runs) {
          if (run.to <= from || run.from >= to) continue;
          final head = math.max(from, run.from) - run.from;
          final tail = math.min(to, run.to) - run.from;
          final whole = head == 0 && tail == run.to - run.from;
          wide += run.upright || whole
              ? run.wide
              : run.shaped.between(head, tail);
        }
        expect(standing.between(from, to), wide, reason: '$from $to');
      }
    }
  });

  test('the end of a long upright text is found without reading all of it', () {
    final text = '日a' * 200;
    final standing = shaped(text);
    final runs = Counted(standing.runs);
    expect(runs.length, 400);
    final last = Standing(standing.whole, runs).between(399, 400);
    expect(last, standing.runs.last.wide);
    expect(runs.reads, lessThan(20));
  });
}
