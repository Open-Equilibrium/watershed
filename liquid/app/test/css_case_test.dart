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

  test('words get their capital where Chromium starts them', () {
    expect(
      inTitle(
        'one-two o\'neil "said" (so) 3rd x_y a.b c/d don’t éa ßa ﬁa 中a – b',
        null,
      ),
      'One-Two O\'neil "Said" (So) 3rd X_y A.B C/D Don’t Éa Ssa Fia 中A – B',
    );
    expect(inTitle('ijs ijzer jij', 'nl'), 'IJs IJzer Jij');
    expect(inTitle('wo rd', null, before: 'n'), 'wo Rd');
  });
}
