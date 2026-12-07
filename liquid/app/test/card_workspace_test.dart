import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/session_card_settings.dart';
import 'package:liquid/src/menu.dart';

import 'card_harness.dart';
import 'fake_backend.dart';

void main() {
  testWidgets('Open in editor opens the thread folder in the first installed '
      'editor, and a chosen one is kept', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    final session = FakeSession();
    final controller = SessionCardSettingsController();
    await pumpCard(
      tester,
      session: session,
      controller: controller,
      height: 1200,
    );

    await tester.tap(find.text('Open in Cursor'));
    await tester.pumpAndSettle();
    expect(session.calls, contains('open in editor cursor'));

    await tester.tap(find.byKey(const Key('choose-editor')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(of: find.byType(Menu), matching: find.text('VS Code')),
    );
    await tester.pumpAndSettle();
    expect(session.calls, contains('open in editor vscode'));
    expect(controller.value.editor, 'vscode');
    expect(find.text('Open in VS Code'), findsOneWidget);
  });

  testWidgets('Machine load is off until chosen, then shows the host\'s CPU, '
      'memory and disk', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    await pumpCard(tester, session: FakeSession(), height: 1200);
    expect(find.text('CPU'), findsNothing);

    await pumpCard(
      tester,
      session: FakeSession(),
      settings: SessionCardSettings(shown: {CardItem.machineLoad}),
      height: 1200,
    );
    expect(find.text('CPU'), findsOneWidget);
    expect(find.text('25%'), findsOneWidget);
    expect(find.text('12.0 GB / 16.0 GB'), findsOneWidget);
    expect(find.text('100 GB free'), findsOneWidget);
  });

  testWidgets('a block dragged onto another takes its place, and the order is '
      'kept', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    final controller = SessionCardSettingsController();
    await pumpCard(
      tester,
      session: dirtySession(),
      controller: controller,
      height: 1200,
    );
    expect(
      tester.getTopLeft(find.text('Statistics')).dy,
      greaterThan(tester.getTopLeft(find.text('Changes')).dy),
    );

    final handle = find.byKey(const Key('block-handle-figures'));
    await tester.drag(
      handle,
      tester.getCenter(find.text('Changes')) - tester.getCenter(handle),
    );
    await tester.pumpAndSettle();
    expect(
      tester.getTopLeft(find.text('Statistics')).dy,
      lessThan(tester.getTopLeft(find.text('Changes')).dy),
    );
    expect(
      controller.value.order.indexOf('figures'),
      lessThan(controller.value.order.indexOf('changes')),
    );
  });

  testWidgets('a focused block handle moves its block with the arrow keys', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    final controller = SessionCardSettingsController();
    await pumpCard(
      tester,
      session: dirtySession(),
      controller: controller,
      height: 1200,
    );
    final before = resolveCardOrder(controller.value.order).indexOf('figures');

    await tester.tap(find.byKey(const Key('block-handle-figures')));
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.pumpAndSettle();
    expect(
      resolveCardOrder(controller.value.order).indexOf('figures'),
      before - 1,
    );
  });
}
