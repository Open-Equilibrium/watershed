import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_break.dart';

const _next = '日本ぁァャっーゝ々゛・:!〜–…％¥あア한글「」、。A1';

void main() {
  String after(String before, {bool keep = false, bool strict = false}) => [
    for (final char in _next.runes)
      breaksBetween(before.runes.single, char, keep: keep, strict: strict)
          ? '1'
          : '0',
  ].join();

  test('lines break between CJK letters and signs as in Chromium', () {
    expect(after('日'), '1111111000000000011111100011');
    expect(after('A'), '1111111000000000001111100000');
    expect(after('」'), '1111111000000000111111100011');
    expect(after('日', strict: true), '1100000000000000011111100011');
    expect(after('」', strict: true), '1100000000000000111111100011');
    expect(after('日', keep: true), '0000000000000000010000100000');
    expect(after('한', keep: true), '0000000000000000010000100000');
    expect(after('A', keep: true), '0000000000000000000000100000');
    expect(after('」', keep: true), '1111111000000000111111100011');
  });
}
