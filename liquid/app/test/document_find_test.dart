import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/document_find.dart';

import 'focus_kit.dart';

void main() {
  Future<void> show(WidgetTester tester, {bool autofocus = false}) => pumpApp(
    tester,
    Scaffold(
      body: DocumentFind(
        label: '',
        autofocus: autofocus,
        onQuery: (_) {},
        onStep: (_) {},
        onClose: () {},
      ),
    ),
  );

  Object? focusedFind() => FocusManager.instance.primaryFocus?.context
      ?.findAncestorWidgetOfExactType<DocumentFind>();

  testWidgets('a find bar built with autofocus takes focus in its field', (
    tester,
  ) async {
    await show(tester, autofocus: true);
    expect(focusedFind(), isNotNull);
  });

  testWidgets('a find bar built without autofocus leaves focus to its caller', (
    tester,
  ) async {
    await show(tester);
    expect(focusedFind(), isNull);
  });
}
