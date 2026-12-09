import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_capture.dart';

void main() {
  test('a capture is named after its site and time, as T3 names it', () {
    final name = browserCaptureName(
      Uri.parse('http://localhost:5173/app'),
      DateTime.fromMillisecondsSinceEpoch(1765296000000),
      Random(1),
    );
    expect(
      name,
      matches(
        RegExp(r'^browser-screenshot-localhost-[0-9a-z]+-[0-9a-f]{8}\.png$'),
      ),
    );
    expect(
      browserCaptureName(Uri.parse('file:///x'), DateTime(2026), Random(1)),
      startsWith('browser-screenshot-page-'),
    );
  });
}
