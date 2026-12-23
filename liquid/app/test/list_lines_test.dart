import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/rich_text/list_lines.dart';

String _applied(String text, LineEdit? edit) =>
    text.replaceRange(edit!.start, edit.end, edit.text);

String _entered(String text, [int? at]) =>
    _applied(text, continueList(text, at ?? text.length));

void main() {
  test('Enter continues, splits and leaves a list', () {
    for (final (text, at, expected) in [
      ('- foo', null, '- foo\n- '),
      ('  * foo', null, '  * foo\n  * '),
      ('- [x] done', null, '- [x] done\n- [ ] '),
      ('-  [x] done', null, '-  [x] done\n- [ ] '),
      ('-  [ ] ', null, ''),
      ('*\t\t[ ] ', null, '*\t\t[ ] \n* '),
      ('1. foobar', 5, '1. fo\n2. obar'),
      ('1. foo\n2. ', null, '1. foo\n'),
      ('- ', null, ''),
      ('1)\t', null, ''),
      ('* [ ] ', null, ''),
      ('1. [x] a\n2. [ ] ', null, '1. [x] a\n'),
      ('1. a\n2. b\n\n3. other', 4, '1. a\n2. \n3. b\n\n3. other'),
      ('1. a\n2. b\n1) x\n3. other', 4, '1. a\n2. \n3. b\n1) x\n3. other'),
    ]) {
      expect(_entered(text, at), expected, reason: text);
    }
    expect(continueList('1234567890. foo', 15), isNull);
    expect(continueList('- foo', 1), isNull);
  });

  test('Enter lifts an empty nested item one level at a time', () {
    var text = '1. parent\n   1. child\n      1. ';
    for (final expected in [
      '1. parent\n   1. child\n   2. ',
      '1. parent\n   1. child\n2. ',
      '1. parent\n   1. child\n',
    ]) {
      text = _entered(text);
      expect(text, expected);
    }
  });

  test('Tab nests an item under the one above, Shift+Tab takes it back', () {
    for (final (text, expected) in [
      ('1. parent\n2. child', '1. parent\n   1. child'),
      ('10. parent\n11. child', '10. parent\n    1. child'),
      ('- parent\n- child', '- parent\n  - child'),
    ]) {
      final caret = text.lastIndexOf('child') + 2;
      final nest = indentList(text, caret, caret)!;
      final nested = _applied(text, nest);
      expect(nested, expected);
      expect(nest.caret, expected.lastIndexOf('child') + 2);
      final lift = outdentList(nested, nest.caret, nest.caret)!;
      expect(_applied(nested, lift), text);
      expect(lift.caret, caret);
    }
  });

  test('Tab moves every selected item and keeps their nesting', () {
    const tests = '- test\n- test\n- test\n  - test\n    - test';
    expect(
      _applied(tests, indentList(tests, 0, 13)),
      '  - test\n  - test\n- test\n  - test\n    - test',
    );
    for (final (text, start, expected) in [
      ('- a\n* [ ] b\n+\tc', 2, '  - a\n  * [ ] b\n  +\tc'),
      ('- [ ] a\n- b\n', 6, '  - [ ] a\n  - b\n'),
      (
        'Notes:\n- a\n- b\n\n- c\n- d',
        0,
        'Notes:\n  - a\n  - b\n\n  - c\n  - d',
      ),
      ('-   a\n  - x\n- b\n- c', 13, '-   a\n  - x\n  - b\n  - c'),
      ('-   a\n- b\n- c\n\n- d', 7, '-   a\n    - b\n    - c\n\n  - d'),
    ]) {
      final edit = indentList(text, start, text.length)!;
      expect(_applied(text, edit), expected);
      expect(edit.caret, expected.length);
    }
    for (final (text, expected) in [
      ('- a\n- b\n  - c\n- d', '- a\n  - b\n    - c\n- d'),
      ('1. a\n2. b\n3. c\n4. d', '1. a\n   1. b\n   2. c\n2. d'),
      (
        '1. a\n2. b\n   1. x\n   2. y\n3. c',
        '1. a\n   1. b\n      1. x\n      2. y\n   2. c',
      ),
    ]) {
      final nest = indentList(text, text.indexOf('b'), text.indexOf('c') + 1)!;
      final nested = _applied(text, nest);
      expect(nested, expected);
      expect(nest.caret, expected.indexOf('c') + 1);
      final lift = outdentList(nested, nested.indexOf('b'), nest.caret)!;
      expect(_applied(nested, lift), text);
    }
    for (final (text, expected) in [
      ('10. a\n- b\n  - c', '10. a\n    - b\n      - c'),
      ('- a\n  - b\n- c', '- a\n    - b\n  - c'),
      (
        '1. a\n2. b\n   1. c\n   2. d\n3. e',
        '1. a\n   1. b\n      1. c\n   2. d\n2. e',
      ),
      ('- a\n- b\n  -\td\n    - c', '- a\n  - b\n    -\td\n        - c'),
    ]) {
      final edit = indentList(text, text.indexOf('b'), text.indexOf('c') + 1);
      expect(_applied(text, edit), expected);
    }
  });

  test('Shift+Tab numbers what it lifts and what it leaves behind', () {
    for (final (text, from, to, expected) in [
      ('9. a\n   1. b\n      - c', 'b', 'c', '9. a\n10. b\n    - c'),
      (
        '8. Plan\n   1. Review\n9. Build\n   - Test',
        'Review',
        'Review',
        '8. Plan\n9. Review\n10. Build\n    - Test',
      ),
      (
        '1. a\n   1. b\n   10. c\n       - d\n2. e',
        'b',
        'd',
        '1. a\n2. b\n3. c\n   - d\n4. e',
      ),
    ]) {
      final end = text.indexOf(to) + to.length;
      expect(
        _applied(text, outdentList(text, text.indexOf(from), end)),
        expected,
      );
    }
    const left = '1. a\n   1. b\n   2. c\n   3. e\n2. d';
    expect(
      _applied(left, outdentList(left, 11, 11)),
      '1. a\n2. b\n   1. c\n   2. e\n3. d',
    );
    const start = '8. a\n   1. b\n9. c';
    final edit = outdentList(start, start.indexOf('b'), start.indexOf('9'))!;
    expect(_applied(start, edit), '8. a\n9. b\n10. c');
    expect(edit.caret, '8. a\n9. b\n'.length);
  });
}
