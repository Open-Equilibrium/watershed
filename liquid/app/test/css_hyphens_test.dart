import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_hyphens.dart';

void main() {
  final system = Hyphens.system;

  test('an oversized word or language never reaches the system', () {
    expect(system.of('understanding' * 8, 'en'), isEmpty);
    expect(system.of('understanding', 'e' * 41), isEmpty);
    expect(system.of('understanding', ''), isEmpty);
  });

  test('new and old languages work after a flood', () {
    system.of('hyphenation', 'en');
    for (var at = 0; at < 200; at++) {
      system.of('understanding', 'x$at');
    }
    expect(
      system.of('understanding', 'en-US'),
      Platform.isMacOS ? contains(5) : isEmpty,
    );
    expect(
      system.of('understanding', 'en'),
      Platform.isMacOS ? contains(5) : isEmpty,
    );
  });
}
