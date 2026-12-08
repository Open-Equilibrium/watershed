import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/session_card_settings.dart';

import 'card_harness.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  testWidgets('Choose what to show opens the thread details menu, which esc '
      'closes', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    await pumpCard(
      tester,
      session: FakeSession(),
      settings: SessionCardSettings(hidden: CardItem.values.toSet()),
      height: 1200,
    );
    await tester.tap(find.byKey(const Key('choose-rows')));
    await tester.pumpAndSettle();
    expectOne(find.text('Show in thread details'));

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(find.text('Show in thread details'));
  });
}
