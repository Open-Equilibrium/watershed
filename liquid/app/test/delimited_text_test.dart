import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/delimited_text.dart';

void main() {
  List<List<String>> rows(String text, [String delimiter = ',']) =>
      readDelimited(text, delimiter).rows;

  test('quoted cells keep separators, quotes and line breaks', () {
    expect(rows('\u{FEFF}a,"b, c","d ""e"""\r\n"f\ng",,h'), [
      ['a', 'b, c', 'd "e"'],
      ['f\ng', '', 'h'],
    ]);
  });

  test('empty text has no rows and a last line break adds none', () {
    expect(rows(''), isEmpty);
    expect(rows('\n\na\n'), [
      ['a'],
    ]);
  });

  test('a .csv separated by semicolons is told by its counts', () {
    expect(rows('a;b\n1,5;2\n'), [
      ['a', 'b'],
      ['1,5', '2'],
    ]);
    expect(rows('a,b\n1;2,3\n'), [
      ['a', 'b'],
      ['1;2', '3'],
    ]);
    expect(rows('a;b\nc;d\n', '\t'), [
      ['a;b'],
      ['c;d'],
    ]);
  });

  test('columns beyond the limit are left out and said to be', () {
    final wide = List.filled(maxTableColumns + 1, 'x').join(',');
    final read = readDelimited(wide, ',');
    expect(read.rows.single, hasLength(maxTableColumns));
    expect(read.columnsCut, isTrue);
    expect(readDelimited('a,b', ',').columnsCut, isFalse);
  });

  test('only .csv and .tsv files are tables', () {
    expect(tableDelimiter('Data.CSV'), ',');
    expect(tableDelimiter('data.tsv'), '\t');
    expect(tableDelimiter('data.txt'), isNull);
  });
}
