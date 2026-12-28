import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_shape.dart';
import 'package:liquid/src/workspace/css/css_style.dart';

Future<void> load(Map<String, Uint8List> fonts) async {
  for (final MapEntry(key: family, value: bytes) in fonts.entries) {
    final loader = FontLoader(family)..addFont(.value(.sublistView(bytes)));
    await loader.load();
  }
}

void main() {
  testWidgets('the font of the first borrowed sign lends the ones after it', (
    tester,
  ) async {
    final more = File('assets/fonts/excalifont.ttf').readAsBytesSync();
    await load({
      'Cochin': File('test/css_conformance/Ahem.ttf').readAsBytesSync(),
      'Menlo': more,
      'Times': more,
    });
    const faces = ['Cochin'];
    bool lent(String text) => const CssFonts()
        .lending(faces, text)
        .pick(faces, '№'.runes.first)
        .families
        .contains('Menlo');
    expect(lent('ℓ №'), isTrue);
    expect(lent('a ℓ b №'), isTrue);
    expect(lent('№ ℓ'), isFalse);
    expect(lent('∆ №'), isFalse);
    expect(lent('a ℓ ก №'), isFalse);
    final shaper = TextShaper(
      AppInk(fonts: const CssFonts(), images: (_) => null),
    );
    final style = CssStyle(const {
      'font-size': 40,
      'font-faces': ['Cochin', 'Menlo'],
    });
    expect(shaper.reach('‥', style), (up: 29, down: 8));
  });

  testWidgets('a borrowed sign brings its own line, not the raised one', (
    tester,
  ) async {
    final low = File('test/css_conformance/Ahem.ttf').readAsBytesSync();
    ByteData.sublistView(low).setInt16(248, 500);
    final tall = File('assets/fonts/excalifont.ttf').readAsBytesSync();
    await load({'Courier': low, 'Georgia': tall});
    final shaper = TextShaper(
      AppInk(fonts: const CssFonts(), images: (_) => null),
    );
    double line(String text) {
      final shaped = shaper.shape(
        text,
        CssStyle(const {
          'font-size': 20,
          'font-faces': ['Courier', 'Georgia'],
        }),
      );
      return shaped.above + shaped.below;
    }

    expect(line('X'), 16);
    expect(line('X‥'), 25);
  });

  test('a font with whole syllables shows them from their letters', () async {
    final font = File('test/css_conformance/Ahem.ttf').readAsBytesSync();
    final data = ByteData.sublistView(font);
    var record = 12;
    while (data.getUint32(record) != 0x636d6170) {
      record += 16;
    }
    data
      ..setUint32(record + 8, font.length)
      ..setUint32(record + 12, 52);
    final table = ByteData(52);
    for (final (at, half) in const [
      ...[0, 1, 3, 10, 0, 12, 12, 0, 0, 40, 0, 0, 0, 2],
      ...[0, 0x20, 0, 0x20, 0, 3, 0, 0xac00, 0, 0xac00, 0, 36],
    ].indexed) {
      table.setUint16(at * 2, half);
    }
    final whole = [...font, ...table.buffer.asUint8List()];
    const family = 'app-font-syllables';
    await load({family: .fromList(whole)});
    const fonts = CssFonts();
    final shaper = TextShaper(AppInk(fonts: fonts, images: (_) => null));
    final style = CssStyle(const {
      'font-size': 10,
      'font-faces': [family],
    });
    double wide(String text) => shaper.shape(text, style).width;
    expect(wide('\u1100\u1161\u1100\u1161'), wide('가가'));
    expect(fonts.lacking([family], '\u1100\u1161\u1102\u1161'), {2, 3});
    expect(fonts.lacking([family], '가👩‍👩'), {1, 3});
  });
}
