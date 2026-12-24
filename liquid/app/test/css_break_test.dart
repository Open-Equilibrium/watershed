import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_break.dart';

const _next = '日本ぁァャっーゝ々゛・:!〜–…％¥あア한글「」、。A1';

void main() {
  String after(String before, {bool keep = false, bool strict = false}) => [
    for (final char in _next.runes)
      breaksBetween(
            before.runes.single,
            char,
            by: (
              all: false,
              any: false,
              keep: keep,
              strict: strict,
              chinese: false,
            ),
          )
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

  void breaks(
    List<String> texts, {
    bool all = false,
    bool keep = false,
    bool chinese = false,
  }) {
    final by = (
      all: all,
      any: false,
      keep: keep,
      strict: false,
      chinese: chinese,
    );
    for (final text in texts) {
      final codes = text.replaceAll('/', '').runes.toList();
      final words = wordsIn(codes);
      final lines = StringBuffer();
      for (final (at, code) in codes.indexed) {
        if (at > 0 && breaksAt(codes, at, words: words, by: by)) {
          lines.write('/');
        }
        lines.writeCharCode(code);
      }
      expect('$lines', text);
    }
  }

  test('lines break between the words of scripts without spaces', () {
    breaks([
      'สวัสดี/ครับ/ยินดี/ต้อนรับ/สู่/ประเทศไทย',
      'กรุงเทพฯ /ราคา50บาท(รวม/ภาษี)แล้ว',
      'ຍິນດີ/ຕ້ອນ/ຮັບ/ສູ່/ປະເທດ/ລາວ',
      'សូម/ស្វាគមន៍មក/កាន់',
      'မြန်မာနိုင်ငံ/မှ/ကြိုဆို',
    ]);
  });

  test('lines break after the signs of every script as in Chromium', () {
    breaks([
      'संख्या१२और(पाठ)है।/यह',
      'Привет,мир!/Как/—/дела…/да',
      'سؤال؟/جواب،نص؛/ثم',
      'א־/ב /ж‐/ж /‐ж',
      '50₽–/60₽ /\$(1) /%/(а)',
      '中/文/“引/号”/中/文',
      '他/说”/是”a“b',
      'é|/à}/ü%ö★ß',
      '1。％/中％/３',
    ]);
    breaks(['他/说”/是”/a“b', '中/〜/％a'], chinese: true);
    breaks(['中文/“引号”/中文', '1。％/中％/３'], keep: true);
    breaks([
      'सं/ख्या/१/२/औ/र/(पा/ठ)/है।/य/ह',
      'П/р/и/в/е/т,/м/и/р!/К/а/к/—/д/е/л/а…/д/а',
      '5/0/₽–/6/0/₽ /\$(1) /%/(а)',
      'é/|/à}/ü%/ö/★/ß',
    ], all: true);
  });
}
