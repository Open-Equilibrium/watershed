import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/app_block.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show mutation;

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  testWidgets('Connections… binds a Table to an alias, and Remove unbinds it', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, [
      const TablePart([]),
      const AppPart(
        'Fitness overview',
        connections: [BridgeAppConnection(alias: 'workouts', table: null)],
      ),
    ]);
    final table = kit.fake.databases.keys.single;
    final view = kit.fake.views[kit.page]!.last;
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(ValueKey(view.id))),
    );
    await tester.pumpAndSettle();
    await mouse.moveTo(tester.getCenter(find.byKey(Key('handle ${view.id}'))));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(Key('handle ${view.id}')));
    await tap(
      tester,
      find.descendant(
        of: find.byType(Menu),
        matching: find.text('Connections…'),
      ),
    );
    final dialog = find.byType(ActionDialog);
    expect(find.text('Connections'), findsOneWidget);
    expect(
      find.descendant(of: dialog, matching: find.text('Cancel')),
      findsNothing,
    );
    expect(
      find.descendant(of: dialog, matching: find.text('Done')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: dialog, matching: find.text('Not connected')),
      findsOneWidget,
    );

    await tap(tester, find.byKey(const Key('connect workouts')));
    await tap(
      tester,
      find.descendant(of: find.byType(Menu), matching: find.text('Expenses')),
    );
    final bind = kit.applied(BridgeMutationKind.bindAppConnection).single;
    expect(
      (bind.block, bind.text, bind.table),
      (view.block, 'workouts', table),
    );
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: dialog, matching: find.text('Expenses')),
      findsOneWidget,
    );

    await tap(tester, find.byKey(const Key('disconnect workouts')));
    await tester.pumpAndSettle();
    expect(kit.applied(BridgeMutationKind.unbindAppConnection), hasLength(1));
    expect(
      find.descendant(of: dialog, matching: find.text('Not connected')),
      findsOneWidget,
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(dialog, findsNothing);
    await mouse.removePointer();
  });

  testWidgets('an App Block keeps its menu at the right edge', (tester) async {
    final kit = PageKit();
    await kit.show(tester, [const AppPart('Fitness overview')]);
    final view = kit.fake.views[kit.page]!.last;

    expect(
      tester.getRect(find.byKey(Key('app more ${view.id}'))).right,
      tester.getRect(find.byType(AppBlock)).right,
    );
  });

  testWidgets('a Page icon leaves the title where it was, clear of the '
      'header', (tester) async {
    final kit = PageKit();
    await kit.show(tester, [const TextPart('Plan')]);
    double top() => tester.getTopLeft(find.byKey(const Key('page-title'))).dy;
    final plain = top();
    final header = tester.getRect(find.byKey(const Key('page-header')));
    expect(plain - header.bottom, greaterThanOrEqualTo(WsMetrics.space8));

    await kit.workspace.apply(
      mutation(BridgeMutationKind.setPageIcon, page: kit.page, text: '🌸'),
    );
    await tester.pumpAndSettle();

    expect(find.byKey(const Key('page icon')), findsOneWidget);
    expect(top(), plain);
  });
}
