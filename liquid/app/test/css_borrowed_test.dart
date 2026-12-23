import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_shape.dart';
import 'package:liquid/src/workspace/css/css_style.dart';

Future<void> load(Map<String, Uint8List> fonts) async {
  for (final MapEntry(key: family, value: bytes) in fonts.entries) {
    final loader = FontLoader(family)
      ..addFont(.value(ByteData.sublistView(bytes)));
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
}
