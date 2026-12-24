import 'package:flutter/widgets.dart' show StringCharacters;
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_halves.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_shape.dart';
import 'package:liquid/src/workspace/css/css_style.dart';
import 'package:liquid/src/workspace/css/css_symbols.dart';

void main() {
  test('wide signs side by side give up their empty half', () {
    String thin(String text) => halved(text).map((at) => text[at]).join();
    expect(thin('漢、。漢'), '、');
    expect(thin('漢。」漢'), '。');
    expect(thin('漢」「漢'), '「');
    expect(thin('（（漢））'), '（）');
    expect(thin('漢・「漢：「漢'), '「「');
    expect(thin('"（漢）"'), '');
    expect(thin('(（漢）)'), '（）');
    expect(thin('漢！」漢？「漢'), '');
    expect(thin('漢」$pinch'), '」');
  });

  test('a danda before the first Devanagari letter stands apart', () {
    expect(leadsWithDanda('। हर'), isTrue);
    expect(leadsWithDanda('3। हर।'), isTrue);
    expect(leadsWithDanda('हर।'), isFalse);
    expect(leadsWithDanda('।'), isFalse);
    expect(leadsWithDanda('।। हर'), isFalse);
    expect(leadsWithDanda('। হর'), isFalse);
  });

  test('signs drawn apart from their letter take room of their own', () {
    int tracks(String word) => tracksIn(word.characters);
    expect(tracks('हर'), 2);
    expect(tracks('क्षमा'), 2);
    expect(tracks('किताब'), 4);
    expect(tracks('वर्षा'), 3);
    expect(tracks('र्के'), 1);
    expect(tracks('পরিবর্তন'), 6);
    expect(tracks('র্মো'), 3);
  });

  test('letters of other scripts take the weights their system font has', () {
    expect(
      [
        for (final weight in [100, 350, 500, 600, 900])
          cutOf(0x939, weight.toDouble()),
      ],
      [30.9, 400, 510, 590, 1000],
    );
    expect(
      [
        for (final weight in [100, 400, 600, 800])
          cutOf(0x639, weight.toDouble()),
      ],
      [1, 400, 622.2, 844.4],
    );
  });

  test('standing letters are as tall as the font Chromium takes for them', () {
    const fonts = CssFonts();
    double tall(String family, String letter, [String language = '']) =>
        fonts.tallness([family], letter.runes.first, language);
    expect(tall('system-ui', '文'), interfaceScale);
    expect(tall('system-ui', '文', 'ja-JP'), 1);
    expect(tall('system-ui', '한'), 1);
    expect(tall('system-ui', '한', 'ko'), koreanTallness);
    expect(tall('Georgia', '文'), 1);
  });

  test('wide signs side by side give up their empty half standing, too', () {
    final shaper = TextShaper(
      AppInk(fonts: const CssFonts(), images: (_) => null),
    );
    final style = CssStyle(const {
      'font-size': 20,
      'writing-mode': 'vertical-rl',
    });
    double tall(String text) => shaper.shape(text, style).width;
    expect(tall('漢」「漢'), tall('漢漢漢漢') - 10);
    expect(tall('漢」漢「'), tall('漢漢漢漢'));
  });

  test('letter spacing leaves joined letters and their numbers together', () {
    String joined(String text) => [
      for (final (at, flows) in flowing(text).indexed)
        if (flows) text[at],
    ].join();
    expect(joined('ab مخبز cd'), 'مخبز ');
    expect(joined('مخبز 12 خبز'), 'مخبز 12 خبز');
    expect(joined('(12) مخبز'), '(12) مخبز');
    expect(joined('ab 12'), '');
  });

  test('a letter and the marks over it take one space', () {
    const fonts = CssFonts();
    final style = CssStyle(const {
      'font-size': 40,
      'font-faces': ['Palatino'],
      'letter-spacing': 4,
    });
    final spans = [...style.spans('abX\u0304\u0323c', fonts)];
    expect([for (final (part, _) in spans) part], ['ab', 'X\u0304\u0323', 'c']);
    final gaps = fonts.gaps('X\u0304\u0323', 'Palatino');
    expect(
      [for (final (_, look) in spans) look.letterSpacing],
      [4, 4 / gaps, 4],
    );
  });

  test('a letter no font has takes the empty box of its first font', () {
    const fonts = CssFonts();
    final style = CssStyle(const {
      'font-size': 40,
      'font-family': ['Palatino'],
      'letter-spacing': 4,
    });
    final spans = [...style.spans('a\u{10fffd}b\u0378', fonts)];
    expect(
      [for (final (part, _) in spans) part],
      ['a', missing, joiner, 'b', missing],
    );
    expect(
      [for (final (_, look) in spans) look.letterSpacing],
      [4, 4, 0, 4, 4],
    );
  });

  test('a sign from a later font keeps the weight the App asks for', () {
    final shaper = TextShaper(
      AppInk(fonts: const CssFonts(), images: (_) => null),
    );
    double wide(List<String> families, String text, num weight) => shaper
        .shape(
          text,
          CssStyle({
            'font-size': 12,
            'font-family': families,
            'font-weight': weight,
          }),
        )
        .width;
    expect(
      wide(['Avenir Next', 'system-ui'], '✓', 800),
      closeTo(wide(['system-ui'], '✓', 800), .01),
    );
    expect(
      wide(['Hiragino Sans'], '✎', 400),
      closeTo(wide(['Avenir Next'], '✎', 400), .01),
    );
  });

  test('upright signs take half their room only in a font that has halves', () {
    final shaper = TextShaper(
      AppInk(fonts: const CssFonts(), images: (_) => null),
    );
    double tall(String family) => shaper
        .shape(
          '、「',
          CssStyle({
            'font-size': 20,
            'font-faces': [family],
            'writing-mode': 'vertical-rl',
          }),
        )
        .width;
    expect(tall('Hiragino Sans'), 30);
    expect(tall('Songti SC'), 40);
  });
}
