import 'package:flutter/widgets.dart' show StringCharacters;
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_halves.dart';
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
}
