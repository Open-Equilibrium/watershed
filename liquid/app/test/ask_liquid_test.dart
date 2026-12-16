import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'page_kit.dart';

void main() {
  testWidgets(
    'leaving the agent shell withdraws Ask Liquid from the Workspace',
    (tester) async {
      final kit = PageKit(statusBar: true);
      await kit.show(tester, const [TextPart('Hello')]);
      expect(kit.workspace.askLiquid, isNotNull);
      await tester.pumpWidget(const SizedBox());
      expect(kit.workspace.askLiquid, isNull);
    },
  );
}
