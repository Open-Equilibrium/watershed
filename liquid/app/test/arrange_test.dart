import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/arrange_layout.dart';
import 'package:liquid/src/workspace/table_rows.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';
import 'page_kit.dart' hide place;

void main() {
  final kit = PageKit();

  List<BridgeView> views() => kit.fake.views[kit.page]!;

  Future<void> setTile(
    WidgetTester tester,
    BridgeView view,
    BridgeTile tile,
  ) async {
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTile,
        page: kit.page,
        view: view.id,
        tile: tile,
      ),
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
    await setTile(tester, plan, const BridgeTile(column: 0, span: 5));
    await setTile(tester, board, const BridgeTile(column: 5, span: 7));
    await setTile(tester, ideas, const BridgeTile(column: 0, span: 5));
  }

  Future<void> arrange(WidgetTester tester) async {
    await tap(tester, find.byKey(const Key('arrange')));
    expectOne(find.byKey(const Key('arrange bar')));
  }

  Future<void> press(
    WidgetTester tester,
    LogicalKeyboardKey key, {
    bool alt = false,
  }) async {
    if (alt) await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    await tester.sendKeyEvent(key);
    if (alt) await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    await tester.pumpAndSettle();
  }

  Iterable<BridgeMutation> tiles() => kit.applied(BridgeMutationKind.setTile);

  (int, int)? placed(BridgeMutation change) => switch (change.tile) {
    final tile? => (tile.column, tile.span),
    null => null,
  };

  testWidgets('Arrange shows its bar; Done and esc end '
      'it', (tester) async {
    await trip(tester);
    await arrange(tester);
    await tap(tester, find.byKey(const Key('arrange done')));
    expectNone(find.byKey(const Key('arrange bar')));
    await arrange(tester);
    await press(tester, LogicalKeyboardKey.escape);
    expectNone(find.byKey(const Key('arrange bar')));
  });

  testWidgets('a Board or a Calendar on a tile of fixed rows keeps that height '
      'and scrolls inside it', (tester) async {
    await kit.show(tester, [
      TablePart([
        for (var n = 0; n < 8; n++)
          expenseRow('r$n', 'Item $n', '2026-11-0${n + 1}', 'food', 1, false),
      ]),
    ]);
    final table = views().firstWhere(
      (view) => view.kind == BridgeBlockKind.database,
    );
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTile,
        page: kit.page,
        view: table.id,
        tile: const BridgeTile(column: 0, span: 12, rows: 2),
      ),
    );
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabLayout,
        page: kit.page,
        view: table.id,
        tab: table.tabs.first.id,
        layout: BridgeLayout.board,
      ),
    );
    await tester.pumpAndSettle();
    expect(
      tester.getSize(find.byKey(const Key('board columns'))).height,
      2 * WsMetrics.rowTable,
    );
    expectOne(
      find.descendant(
        of: find.byKey(const Key('board column')).first,
        matching: find.byType(SingleChildScrollView),
      ),
    );

    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabLayout,
        page: kit.page,
        view: table.id,
        tab: table.tabs.first.id,
        layout: BridgeLayout.calendar,
      ),
    );
    await tester.pumpAndSettle();
    expect(
      tester.getSize(find.byKey(const Key('calendar grid'))).height,
      2 * WsMetrics.rowTable,
    );
  });

  testWidgets('arrow keys move the selected tile, ⌥ and arrows resize '
      'it', (tester) async {
    await trip(tester);
    await arrange(tester);
    final plan = views().first;
    final board = views()[2];
    await tap(tester, find.byKey(Key('tile ${board.id}')));
    expectOne(find.text('7 of 12'));
    await press(tester, LogicalKeyboardKey.arrowLeft);
    expect(placed(tiles().last), (4, 7));
    await press(tester, LogicalKeyboardKey.arrowRight, alt: true);
    expect(placed(tiles().last), (4, 8));
    await press(tester, LogicalKeyboardKey.arrowUp);
    final moved = kit.applied(BridgeMutationKind.moveViews).single;
    expect(
      (moved.view, moved.lastView, moved.after),
      (board.id, board.id, plan.id),
    );
    expect(views()[1].id, board.id);
  });

  testWidgets('dragging the right edge resizes in whole '
      'columns', (tester) async {
    await trip(tester);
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

  testWidgets('a tile’s measured height stays on the device and is asked for '
      'once', (tester) async {
    await kit.show(tester, [
      for (var at = 0; at < 8; at++) const WhiteboardPart(),
    ]);
    final first = views().first;
    await setTile(tester, first, const BridgeTile(column: 0, span: 6));
    final asked = kit.fake.recalled.length;
    expect(asked, greaterThan(0));
    await setTile(tester, first, const BridgeTile(column: 1, span: 6));
    expect(kit.fake.recalled.length, asked);
    await tester.pump(const Duration(seconds: 2));
    expect(kit.fake.device.keys, contains('height/${first.id}'));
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

  testWidgets('a Table with fixed rows shows that many before it scrolls', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    final table = views().single;
    await setTile(
      tester,
      table,
      const BridgeTile(column: 0, span: 12, rows: 3),
    );
    expect(
      tester.getSize(find.byKey(const Key('table rows'))).height,
      3 * WsMetrics.rowTable,
    );
  });

  testWidgets('the Page header keeps Arrange at its right edge', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Plan')]);
    final header = tester.getRect(find.byKey(const Key('page-header')));
    final arrange = tester.getRect(find.byKey(const Key('arrange')));
    expect(arrange.right, closeTo(header.right - WsMetrics.space4, 1));
  });

  testWidgets('a Section that starts after another keeps its divider when '
      'arranged', (tester) async {
    await kit.show(tester, [const TextPart('Plan'), const TextPart('Ideas')]);
    final [plan, ideas] = views();
    await setTile(tester, plan, const BridgeTile(column: 0, span: 5));
    expect(
      tester.getSize(find.byKey(const Key('section-divider'))).height,
      greaterThan(0),
    );
  });

  test('a narrow tile under half the grid keeps its half whatever is above '
      'it', () {
    BridgeView section(String id, int column) => BridgeView(
      id: id,
      block: id,
      title: '',
      kind: BridgeBlockKind.section,
      tabs: const [],
      tile: BridgeTile(column: column, span: 3),
    );
    final rects = place(
      tilesOf([section('right', 6), section('left', 0)]),
      width: arrangedWidth,
      narrow: true,
      heightOf: (_) => 100,
    );
    expect(rects.first.left, closeTo((arrangedWidth + tileGap) / 2, 1));
  });

  test('a rule beside a tile spans its whole height once, however many '
      'stack on the left', () {
    const left = [Rect.fromLTWH(0, 0, 100, 50), Rect.fromLTWH(0, 66, 100, 50)];
    const right = Rect.fromLTWH(116, 0, 100, 116);
    expect(
      ruleBeside(right, [...left, right]),
      const Rect.fromLTWH(108, 0, 1, 116),
    );
  });

  testWidgets('Sections side by side are divided by a rule outside Arrange', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Plan'), const TextPart('Ideas')]);
    final [plan, ideas] = views();
    await setTile(tester, plan, const BridgeTile(column: 0, span: 6));
    await setTile(tester, ideas, const BridgeTile(column: 6, span: 6));
    expectOne(find.byKey(ValueKey('rule ${ideas.id}')));
    await setTile(tester, ideas, const BridgeTile(column: 0, span: 6));
    expectNone(find.byKey(ValueKey('rule ${ideas.id}')));
  });

  testWidgets('a Section wider than the reading width keeps its Paragraphs '
      'on its left edge', (tester) async {
    await kit.show(tester, [const TextPart('Plan')]);
    final plan = views().single;
    await setTile(tester, plan, const BridgeTile(column: 0, span: 10));
    expect(
      tester.getTopLeft(section(0)).dx,
      tester.getTopLeft(find.byKey(Key('tile ${plan.id}'))).dx,
    );
  });
}
