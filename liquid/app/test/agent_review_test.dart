import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/role.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/page_views.dart' show keptViewWindows;
import 'package:liquid/src/workspace/windowed_list.dart' show windowItems;
import 'package:liquid/src/workspace/workspace_state.dart' show OpenPage;

import 'core_kit.dart';
import 'history_test.dart' show inHistory;

const _everything = BridgeAllows(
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

Future<ReviewedKit> _reviewedTwoViews(WidgetTester tester) async {
  final kit = ReviewedKit();
  await kit.show(tester, [const TextPart('Groceries'), TablePart(expenses)]);
  kit
    ..change(
      mutation(.addTableView, page: kit.page, block: kit.table, text: 'Again'),
    )
    ..amount('r1', '90');
  await tester.pumpAndSettle();
  return kit;
}

void main() {
  testWidgets('a burst of changes to review reads the marks once more', (
    tester,
  ) async {
    final kit = ReviewedKit();
    await kit.show(tester, [TablePart(expenses)]);
    final held = kit.core.holds['review_marks'] = Completer();
    kit.core.calls.clear();
    for (var amount = 91; amount <= 96; amount++) {
      kit.amount('r1', '$amount');
      await tester.pump();
    }
    expect(kit.core.called('review_marks'), hasLength(1));
    held.complete();
    await tester.pumpAndSettle();
    expect(kit.core.called('review_marks'), hasLength(2));
  });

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
    TextStyle number(int n) => tester
        .widget<Text>(
          find.descendant(
            of: find.byKey(ValueKey('review number $n')),
            matching: find.text('$n'),
          ),
        )
        .style!;
    final tide = tester.element(find.byKey(Key('review mark $block'))).ws.tide;
    expect([number(1).color, number(2).color], [tide, tide]);
    expect(number(1).fontWeight, WsMetrics.fwBold);
    expect(number(2).fontWeight, isNot(WsMetrics.fwBold));
    expect(find.byKey(Key('review mark $block')), findsOneWidget);
    expect(kit.cellMark('r1', 'amount'), findsOneWidget);
    expect(find.text('1 row removed by Tide'), findsOneWidget);
    expect(find.text('1 of 3'), findsOneWidget);
    expect(find.byTooltip(changed.title), findsOneWidget);

    await tester.tap(find.byKey(const Key('review next')));
    await tester.pumpAndSettle();
    expect(find.text('2 of 3'), findsOneWidget);
    expect(number(1).fontWeight, isNot(WsMetrics.fwBold));
    expect(number(2).fontWeight, WsMetrics.fwBold);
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

    await tester.tap(find.byKey(const Key('review keep')));
    await tester.pumpAndSettle();
    expect(
      kit.pending.map((pending) => pending.action),
      isNot(contains(made.action)),
    );
    expect(find.byKey(Key('review mark $block')), findsNothing);
    expect(find.textContaining('of 2'), findsOneWidget);

    await tester.tap(find.text('Keep all on Page'));
    await tester.pumpAndSettle();
    expect(kit.pending, isEmpty);
    expect(find.byKey(const Key('review bar')), findsNothing);
    expect(kit.cellMark('r1', 'amount'), findsNothing);
  });

  testWidgets('an App’s draft is a change on the review bar, which reverts and '
      'keeps it', (tester) async {
    final kit = ReviewedKit();
    await kit.show(tester, [const TextPart('Groceries')]);
    final mark = find.byKey(Key('review mark ${kit.newApp().block}'));
    void draft(String text) => kit.agent('app draft write', {
      'app': 'Import',
      'path': 'notes.ts',
      'text': text,
    });
    draft('export const x = 1;');
    await tester.pumpAndSettle();
    expect(mark, findsOneWidget);
    expect(find.text('1 of 2'), findsOneWidget);
    expect(find.byTooltip(kit.pending.first.title), findsOneWidget);

    await tester.tap(find.byKey(const Key('review revert')));
    await tester.pumpAndSettle();
    expect(find.textContaining('of 1'), findsOneWidget);
    expect(mark, findsOneWidget);

    draft('export const x = 2;');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Keep all on Page'));
    await tester.pumpAndSettle();
    expect(kit.pending, isEmpty);
    expect(mark, findsNothing);
    expect(find.byKey(const Key('review bar')), findsNothing);
  });

  testWidgets('the review popup opens under the current change and waits at '
      'the Page foot while the change is out of view', (tester) async {
    final kit = ReviewedKit();
    await kit.show(tester, [
      const TextPart('Groceries'),
      TablePart(expenses),
      for (var line = 0; line < 40; line++) TextPart('Line $line'),
    ]);
    final made = find.byKey(ValueKey(kit.newApp().id));
    kit.amount('r1', '90');
    await tester.pumpAndSettle();
    final popup = find.byKey(const Key('review bar'));

    expect(tester.getRect(popup).top, tester.getRect(kit.row('r1')).bottom);

    await tester.tap(find.byKey(const Key('review next')));
    await tester.pumpAndSettle();
    expect(tester.getRect(popup).top, tester.getRect(made).bottom);

    final page = find
        .ancestor(of: made, matching: find.byType(CustomScrollView))
        .first;
    final bottom = tester.getRect(page).bottom;
    await tester.drag(page, const Offset(0, -2000));
    await tester.pumpAndSettle();
    expect(tester.getRect(popup).bottom, bottom - 6);
  });

  testWidgets('scrolling a long Page past the anchored Block re-anchors the '
      'review popup without reading the Page’s View windows over and over', (
    tester,
  ) async {
    final kit = ReviewedKit();
    await kit.show(tester, const [TextPart('')]);
    for (var paste = 0; paste < 5; paste++) {
      final last = kit.change(
        mutation(
          .addSection,
          page: kit.page,
          after: kit.views.first.id,
          text: '',
        ),
      );
      kit.change(
        mutation(
          .pasteMarkdown,
          page: kit.page,
          view: last.view,
          at: 1,
          text: 'Line\n```\ncode\n```\n' * 210,
        ),
      );
    }
    final count = kit.core.ask(.views, page: kit.page).count;
    final first = kit.newApp();
    await tester.pumpAndSettle();
    final controller = tester
        .widget<CustomScrollView>(
          find
              .ancestor(
                of: find.byKey(ValueKey(first.id)),
                matching: find.byType(CustomScrollView),
              )
              .first,
        )
        .controller!;
    final windows = (count / windowItems).ceil();
    expect(windows, greaterThan(2 * keptViewWindows));
    int reads() => kit.core.asked.where((asked) => asked.kind == .views).length;
    kit.core.asked.clear();

    const steps = keptViewWindows + 2;
    for (var step = 1; step <= steps; step++) {
      controller.jumpTo(controller.position.maxScrollExtent * step / steps);
      await tester.pumpAndSettle();
    }
    final settled = reads();
    await tester.pumpAndSettle();
    expect(reads(), settled);
    expect(settled, inInclusiveRange(1, 2 * windows));
    expect(tester.takeException(), isNull);
  });

  testWidgets('two Views of one Table with a reviewed row anchor the review '
      'popup once, under the row of the first View', (tester) async {
    final kit = await _reviewedTwoViews(tester);
    expect(tester.takeException(), isNull);
    expect(kit.row('r1'), findsNWidgets(2));
    expect(
      tester.getRect(find.byKey(const Key('review bar'))).top,
      tester.getRect(kit.row('r1').first).bottom,
    );
  });

  testWidgets('deleting the View the review popup is anchored to moves it to '
      'the other View of that Table', (tester) async {
    final kit = await _reviewedTwoViews(tester);
    final anchored = kit.views.firstWhere((view) => view.kind == .database);
    kit.change(mutation(.removeView, page: kit.page, view: anchored.id));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(
      tester.getRect(find.byKey(const Key('review bar'))).top,
      tester.getRect(kit.row('r1')).bottom,
    );
  });

  testWidgets('hovering a changed Block shows what changed it and when', (
    tester,
  ) async {
    final kit = ReviewedKit();
    await kit.show(tester, const [TextPart('Groceries')]);
    final made = kit.newApp().id;
    await tester.pumpAndSettle();

    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: .zero);
    await mouse.moveTo(tester.getCenter(find.byKey(ValueKey(made))));
    await tester.pump(const Duration(seconds: 2));
    expect(find.textContaining('Changed by'), findsOneWidget);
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
  });

  testWidgets('the sidebar counts each Page’s changes to review', (
    tester,
  ) async {
    final kit = ReviewedKit();
    await kit.show(tester, [TablePart(expenses)]);
    kit
      ..amount('r1', '90')
      ..amount('r2', '90');
    await tester.pumpAndSettle();

    final count = find.byKey(Key('review count ${kit.page}'));
    expect(
      find.descendant(of: count, matching: find.text('2')),
      findsOneWidget,
    );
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

  testWidgets('History filters to agents and to what is left to review, and '
      'keeps an entry', (tester) async {
    final kit = ReviewedKit();
    await kit.show(tester, [TablePart(expenses)]);
    kit
      ..change(mutation(.renamePage, page: kit.page, text: 'Budget'))
      ..amount('r1', '90');
    final changed = kit.pending.single.action;
    kit.core.now((bridge) => bridge.keep(actions: [changed]));
    kit.agent('row add', {
      'table': kit.table,
      'set': ['Name=Rent'],
    });
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('sidebar history')));
    await tester.pumpAndSettle();
    final renamed = inHistory(find.textContaining('“Budget”'));

    expect(inHistory(find.text('To review')), findsWidgets);
    expect(inHistory(find.text('Kept by you')), findsOneWidget);
    expect(renamed, findsWidgets);

    await tester.tap(find.byKey(const Key('filter actor')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Agents').last);
    await tester.pumpAndSettle();
    expect(renamed, findsNothing);
    expect(inHistory(find.text('Kept by you')), findsOneWidget);

    await tester.tap(find.byKey(const Key('filter to review')));
    await tester.pumpAndSettle();
    expect(inHistory(find.text('Kept by you')), findsNothing);

    await tester.tap(inHistory(find.byKey(const Key('history keep'))));
    await tester.pumpAndSettle();
    expect(kit.pending, isEmpty);
  });
}
