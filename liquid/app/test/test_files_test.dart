import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/diff/test_files.dart';

void main() {
  test('tests and mocks count as test files, by name or folder', () {
    for (final path in [
      'src/app.test.ts',
      'lib/parser_test.dart',
      'pkg/tests/run.py',
      'web/__mocks__/api.ts',
      'core/FooTest.java',
    ]) {
      expect(isTestFile(path), isTrue, reason: path);
    }
  });

  test('code, docs and generated files are not test files', () {
    for (final path in [
      'src/app.ts',
      'lib/Latest.java',
      'README.md',
      'package-lock.json',
      'src/__generated__/api.ts',
    ]) {
      expect(isTestFile(path), isFalse, reason: path);
    }
  });
}
