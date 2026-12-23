import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

final _fixed = RegExp(r'\.delayed\(|\bsleep\(');

const _allowed = {
  'focus_kit.dart',
  'core_kit.dart',
  'conversation_block_test.dart',
};

void main() {
  test('a test waits for an event with answer, not for a fixed time', () {
    expect([
      for (final file in Directory('test').listSync().whereType<File>())
        if (!_allowed.contains(file.uri.pathSegments.last) &&
            _fixed.hasMatch(file.readAsStringSync()))
          file.path,
    ], isEmpty);
  });
}
