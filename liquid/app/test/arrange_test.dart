import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/table_rows.dart';

import 'core_kit.dart' hide place;
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  List<BridgeView> views() => kit.views;

  Future<void> arrange(WidgetTester tester) async {
    await tap(tester, find.byKey(const Key('arrange')));
    expectOne(find.byKey(const Key('arrange bar')));
    expectNone(find.bySemanticsLabel('Write at the end'));
  }

  Iterable<BridgeMutation> tiles() => kit.applied(.setTile);

  testWidgets('Arrange starts on the first tile for keyboard users', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tabTo(tester, keyed('arrange'));
    await key(tester, .enter);
    await chord(tester, .altLeft, .arrowLeft);
    expect(tiles(), isNotEmpty);
  });

  for (final arranged in [false, true]) {
    testWidgets(
      'the click area below the Blocks is never empty, ${arranged ? 'on an arranged Page' : 'when the Page is taller than the window'}',
      (tester) async {
        await kit.show(tester, [
          for (var line = 0; line < 60; line++) TextPart('Line $line'),
        ]);
        if (arranged) await arrange(tester);
        final page = tester.getCenter(find.byType(CustomScrollView).last);
        for (var step = 0; step < 16; step++) {
          await tester.sendEventToBinding(
            PointerScrollEvent(
              position: page,
              scrollDelta: const Offset(0, 800),
            ),
          );
          await tester.pump();
        }
        await tester.pumpAndSettle();
        expect(
          tester.getSize(find.byKey(const Key('page-tail'))).height,
          greaterThanOrEqualTo(WsMetrics.lhProse),
        );
      },
    );
  }

  testWidgets('dragging a Table’s bottom edge in Arrange sets its fixed rows', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    final table = views().single;
    await arrange(tester);
    await tester.drag(
      find.byKey(Key('height ${table.id}')),
      const Offset(0, 4 * WsMetrics.rowTable),
    );
    await tester.pumpAndSettle();
    expect(tiles().last.tile?.rows, tableShownRows + 4);
  });
}
