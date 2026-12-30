import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/table_rows.dart';

import 'core_kit.dart' hide place;
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  List<BridgeView> views() => kit.views;

  Future<void> setTile(
    WidgetTester tester,
    BridgeView view,
    Tile tile,
  ) async {
    await kit.workspace.apply(
      mutation(.setTile, page: kit.page, view: view.id, tile: tile),
    );
    await tester.pumpAndSettle();
  }

  Future<void> trip(WidgetTester tester) async {
    await kit.show(tester, [
      const TextPart('Plan'),
      const TextPart('Five days in Lisbon'),
      const WhiteboardPart([]),
      const TextPart('Ideas'),
    ]);
    final [plan, _, board, ideas] = views();
    await setTile(tester, plan, const Tile(column: 0, span: 5));
    await setTile(tester, board, const Tile(column: 5, span: 7));
    await setTile(tester, ideas, const Tile(column: 0, span: 5));
  }

  Future<void> arrange(WidgetTester tester) async {
    await tap(tester, find.byKey(const Key('arrange')));
    expectOne(find.byKey(const Key('arrange bar')));
    expectNone(find.bySemanticsLabel('Write at the end'));
  }

  Future<void> press(
    WidgetTester tester,
    LogicalKeyboardKey key, {
    bool alt = false,
  }) async {
    if (alt) await tester.sendKeyDownEvent(.altLeft);
    await tester.sendKeyEvent(key);
    if (alt) await tester.sendKeyUpEvent(.altLeft);
    await tester.pumpAndSettle();
  }

  Iterable<BridgeMutation> tiles() => kit.applied(.setTile);

  (int, int)? placed(BridgeMutation change) => switch (change.tile) {
    final tile? => (tile.column, tile.span),
    null => null,
  };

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

  testWidgets('arrow keys move the selected tile, ⌥ and arrows resize '
      'it', (tester) async {
    await trip(tester);
    await arrange(tester);
    final plan = views().first;
    final board = views()[2];
    await tap(tester, find.byKey(Key('tile ${board.id}')));
    expectOne(find.text('7 of 12'));
    await press(tester, .arrowLeft);
    expect(placed(tiles().last), (4, 7));
    await press(tester, .arrowRight, alt: true);
    expect(placed(tiles().last), (4, 8));
    await press(tester, .arrowUp);
    final moved = kit.applied(.moveViews).single;
    expect(
      (moved.view, moved.lastView, moved.after),
      (board.id, board.id, plan.id),
    );
    expect(views()[1].id, board.id);
  });

  testWidgets('dragging the right edge resizes in whole '
      'columns', (tester) async {
    await trip(tester);
    expect(
      tester
          .getSize(find.byKey(const Key('page-tail'), skipOffstage: false))
          .height,
      lessThan(tester.getSize(find.byType(CustomScrollView).last).height),
      reason: 'the tail only fills what the Blocks leave of the view',
    );
    await arrange(tester);
    final board = views()[2];
    final page = tester.getRect(find.byKey(const Key('arranged page')));
    final column = (page.width + 16) / 12;
    await tester.drag(
      find.byKey(Key('resize ${board.id}')),
      Offset(-2 * column, 0),
    );
    await tester.pumpAndSettle();
    expect(placed(tiles().last), (5, 5));
  });

  testWidgets('a click below an arranged Page reveals a Section that sits high '
      'above a taller neighbour', (tester) async {
    await kit.show(tester, [
      TextPart([for (var line = 0; line < 120; line++) '$line'].join('\n')),
      const TextPart('Plan'),
    ]);
    final [tall, plan] = views();
    await setTile(tester, tall, const Tile(column: 5, span: 7));
    await setTile(tester, plan, const Tile(column: 0, span: 5));
    final scroll = tester
        .widget<CustomScrollView>(find.byType(CustomScrollView).last)
        .controller!;
    scroll.jumpTo(scroll.position.maxScrollExtent);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('page-tail')));
    expectOne(
      inside(
        find.byKey(ValueKey('tile ${plan.id}')),
        find.byType(SectionEditor),
      ),
    );
  });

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
