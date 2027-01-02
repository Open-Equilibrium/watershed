import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_view.dart';
import 'package:liquid/src/workspace/explorer.dart' show Explorer;
import 'package:liquid/src/workspace/history_line.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/role.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show OpenPage;

import 'core_kit.dart';
import 'focus_kit.dart';

const _everything = Allows(
  read: true,
  comment: true,
  propose: true,
  apply: true,
  approve: true,
  manage: true,
);

extension AgentAtWork on CoreKit {
  void letAgentDelete() {
    final deletes = change(
      mutation(
        .createRole,
        roleSetup: const BridgeRoleSetup(
          name: 'Deletes without asking',
          grants: [BridgeGrant(kind: .workspace, allows: _everything)],
          sensitive: [],
        ),
      ),
    );
    final agent = core.bridge.builtInAgent();
    change(mutation(.setAgentRole, agent: agent, role: deletes.role));
    core.allowAgent(role: deletes.role!);
  }
}

class ReviewedKit({super.statusBar}) extends CoreKit {
  String get table =>
      core.tables.firstWhere((table) => table.name == 'Expenses').id;

  List<BridgePending> get pending => core.now((bridge) => bridge.toReview());

  Finder row(String name) => find.byKey(ValueKey('row ${id(name)}'));

  Finder cellMark(String row, String field) =>
      find.byKey(ValueKey('review cell ${id(row)} ${id(field)}'));

  @override
  Future<void> add(List<Part> parts) async {
    await super.add(parts);
    letAgentDelete();
  }

  Object? agent(String command, Map<String, Object?> args) =>
      core.agent(command, args);

  void amount(String row, String amount) => agent('row set', {
    'table': table,
    'rows': [id(row)],
    'set': ['Amount=$amount'],
  });

  String amountOf(String row) => core
      .rowsOf(table)
      .firstWhere((kept) => kept.id == id(row))
      .cells
      .firstWhere((cell) => cell.field == id('amount'))
      .value
      .number
      .toString();

  BridgeView newApp() {
    agent('app new', {'page': page, 'name': 'Import'});
    return views.first;
  }
}

void main() {
  testWidgets('an agent’s changes are marked on the Page, stepped through on '
      'the review bar and kept', (tester) async {
    final kit = ReviewedKit();
    await kit.show(tester, [const TextPart('Groceries'), TablePart(expenses)]);
    kit.agent('row rm', {
      'table': kit.table,
      'rows': [kit.id('r2')],
    });
    final block = kit.newApp().block;
    kit.amount('r1', '90');
    await tester.pumpAndSettle();
    final [changed, made, _] = kit.pending;
    expect(find.byKey(Key('review mark $block')), findsOneWidget);
    expect(kit.cellMark('r1', 'amount'), findsOneWidget);
    expectTexts(['1 row removed by Tide', '1 of 3']);
    expect(find.byTooltip(changed.title), findsOneWidget);

    await tester.tap(find.byKey(const Key('review next')));
    await tester.pumpAndSettle();
    expect(find.text('2 of 3'), findsOneWidget);
    expect(find.byTooltip(made.title), findsOneWidget);

    kit.agent('row add', {
      'table': kit.table,
      'set': ['Name=Rent'],
    });
    await tester.pumpAndSettle();
    expect(find.text('3 of 4'), findsOneWidget);
    expect(find.byTooltip(made.title), findsOneWidget);
    final added = kit.pending.first.action;
    kit.core.now((bridge) => bridge.keep(actions: [added]));
    await tester.pumpAndSettle();
    expect(find.text('2 of 3'), findsOneWidget);

    final running = tester.widget<CssView>(find.byType(CssView)).app;
    await tester.tap(find.byKey(const Key('review keep')));
    await tester.pumpAndSettle();
    expect(
      kit.pending.map((pending) => pending.action),
      isNot(contains(made.action)),
    );
    expect(find.byKey(Key('review mark $block')), findsNothing);
    expect(tester.widget<CssView>(find.byType(CssView)).app, same(running));
    expect(find.textContaining('of 2'), findsOneWidget);

    kit.amount('r1', '91');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Keep all on Page'));
    await tester.pumpAndSettle();
    expect(kit.pending, isEmpty);
    expect(find.byKey(const Key('review bar')), findsNothing);
    expect(kit.cellMark('r1', 'amount'), findsNothing);
  });

  testWidgets('Revert on the review bar reverts the shown change, and a '
      'refused one says why', (tester) async {
    final kit = ReviewedKit(statusBar: true);
    await kit.show(tester, [TablePart(expenses)]);
    final before = kit.amountOf('r1');
    kit.amount('r1', '90');
    await tester.pumpAndSettle();
    expect(kit.amountOf('r1'), isNot(before));

    await tester.tap(find.byKey(const Key('review revert')));
    await tester.pumpAndSettle();
    expect(kit.amountOf('r1'), before);
    expect(kit.pending, isEmpty);

    kit
      ..amount('r1', '90')
      ..change(
        mutation(
          .setCell,
          block: kit.table,
          row: kit.id('r1'),
          field: kit.id('amount'),
          cell: cell(.number, number: 95),
        ),
      );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('review revert')));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('“Changed a cell of “Expenses”” changed it later'),
      findsOneWidget,
    );
    expect(kit.pending, hasLength(1));

    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, find.byKey(const Key('filter to review')));
    await tap(tester, find.byKey(const Key('history keep')));
    expect(kit.pending, isEmpty);
  });

  testWidgets(
    'review continues on the next loaded change after a double click',
    (tester) async {
      final kit = ReviewedKit();
      await kit.show(tester, [TablePart(expenses)]);
      for (var i = 0; i < 68; i++) {
        kit.agent('row add', {
          'table': kit.table,
          'set': ['Name=Item $i'],
        });
      }
      await tap(tester, find.byKey(const Key('sidebar history')));
      await tap(tester, find.byKey(const Key('filter to review')));
      final scroll = tester
          .widget<CustomScrollView>(find.byKey(const Key('history changes')))
          .controller!;
      for (var i = 0; i < 2; i++) {
        scroll.jumpTo(scroll.position.maxScrollExtent);
        await tester.pumpAndSettle();
      }
      final rows = find.byType(HistoryRow);
      final target = rows.at(rows.evaluate().length - 4);
      final offset = scroll.offset;
      await tap(tester, target);
      final next = tester
          .widgetList<HistoryRow>(rows)
          .toList()
          .reversed
          .take(3)
          .map((row) => row.line.id)
          .toList();
      (String, bool) chosen() => tester
          .widgetList<HistoryRow>(rows)
          .singleWhere((row) => row.chosen)
          .line
          .id;
      final keep = find.byKey(const Key('history keep'));
      await tap(tester, keep);
      await tap(tester, keep);
      expect(kit.pending, hasLength(67));
      expect(scroll.offset, greaterThan(offset / 2));
      expect(chosen(), next.last);
      final chosenRow = find.byWidgetPredicate(
        (widget) => widget is HistoryRow && widget.chosen,
      );
      final place = tester.getTopLeft(chosenRow);
      kit.agent('row add', {
        'table': kit.table,
        'set': ['Name=Arrived meanwhile'],
      });
      await tester.pumpAndSettle();
      expect(kit.pending, hasLength(68));
      expect(tester.getTopLeft(chosenRow), place);
      await tester.pump(const Duration(milliseconds: 500));
      await tap(tester, find.text('Revert change'));
      expect(kit.pending, hasLength(67));
      expect(chosen(), next[1]);
    },
  );

  testWidgets('the sidebar counts each Page’s changes to review', (
    tester,
  ) async {
    final kit = ReviewedKit();
    await kit.show(tester, [TablePart(expenses)]);
    kit
      ..amount('r1', '90')
      ..amount('r2', '90');
    await tester.pumpAndSettle();

    final area = kit.core.areas.first.id;
    final untouched = kit.change(
      mutation(.createPage, area: area, text: 'Receipts'),
    );
    final made = kit.agent('page new', {'title': 'Vendors'}) as Map;
    await tester.pumpAndSettle();

    Finder badge(String page) => find.byKey(Key('review count $page'));
    expectOne(inside(badge(made['page'] as String), find.text('1')));
    expectOne(inside(find.byType(Explorer), find.text('Receipts')));
    expectNone(badge(untouched.page!));
    final count = badge(kit.page);
    expectOne(inside(count, find.text('2')));
    expect(
      tester.getSemantics(count).label,
      contains('2 agent changes to review'),
    );
  });

  testWidgets('a Page an agent created says so and is kept from its banner', (
    tester,
  ) async {
    final kit = ReviewedKit();
    await kit.show(tester, const [TextPart('Budget')]);
    final made = kit.agent('page new', {'title': 'Vendors'}) as Map;
    kit.workspace.open.value = OpenPage(
      kit.core.areas.first.id,
      made['page'] as String,
    );
    await tester.pumpAndSettle();

    expect(find.textContaining('Tide created this Page'), findsOneWidget);
    expect(find.byKey(const Key('review bar')), findsNothing);
    await tester.tap(find.byKey(const Key('review banner keep')));
    await tester.pumpAndSettle();
    expect(kit.pending, isEmpty);
    expect(find.textContaining('Tide created this Page'), findsNothing);
  });

  testWidgets('review actions stay in reach on narrow Pages', (tester) async {
    final kit = ReviewedKit();
    await kit.show(tester, [TablePart(expenses)]);
    kit
      ..amount('r1', '90')
      ..amount('r2', '91');
    const actions = ['previous', 'next', 'revert', 'keep', 'keep all'];
    await tester.binding.setSurfaceSize(const Size(387, 700));
    await tester.pumpAndSettle();
    for (final action in actions) {
      expectOne(keyed('review $action').hitTestable());
    }
    await tap(tester, keyed('review keep'));
    expect(kit.pending, hasLength(1));
  });

  testWidgets('the review popup anchors in one View and follows when it is '
      'deleted', (tester) async {
    final kit = ReviewedKit();
    await kit.show(tester, [TablePart(expenses)]);
    kit
      ..change(
        mutation(.addTableView, page: kit.page, block: kit.table, text: 'More'),
      )
      ..amount('r1', '90');
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    double bar() => tester.getRect(find.byKey(const Key('review bar'))).top;
    expect(bar(), tester.getRect(kit.row('r1').first).bottom);

    final first = kit.views.firstWhere((view) => view.kind == .database);
    kit.change(mutation(.removeView, page: kit.page, view: first.id));
    await tester.pumpAndSettle();
    expect(bar(), tester.getRect(kit.row('r1')).bottom);
  });
}
