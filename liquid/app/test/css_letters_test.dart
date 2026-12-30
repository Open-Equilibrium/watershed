import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_shape.dart';
import 'package:liquid/src/workspace/css/css_style.dart';

void main() {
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
}
