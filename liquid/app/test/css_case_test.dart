import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_case.dart';

void main() {
  test('texts change case by their language as in Chromium', () {
    expect(
      inUpper('Άνθρωπος και ύδωρ ϊδιο ΐ ή ώρα αϋπνία άυλος', 'el'),
      'ΑΝΘΡΩΠΟΣ ΚΑΙ ΥΔΩΡ ΪΔΙΟ Ϊ Ή ΩΡΑ ΑΫΠΝΙΑ ΑΫΛΟΣ',
    );
    expect(inUpper('Άνθρωπος ŉa ﬁ և ß', null), 'ΆΝΘΡΩΠΟΣ ʼNA FI ԵՒ SS');
    expect(inUpper('fiili ılık', 'tr-TR'), 'FİİLİ ILIK');
    expect(inLower('FIİLI', 'az'), 'fıilı');
    expect(inLower('ΣΟΦΟΣ ΟΣ Σ', null), 'σοφος ος σ');
  });
}
