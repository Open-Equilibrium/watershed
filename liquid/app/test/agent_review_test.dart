import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/windowed_list.dart' show windowItems;

import 'history_test.dart' show entry, inHistory, you;
import 'page_kit.dart';

BridgeActor liquidAi(PageKit kit) =>
    BridgeActor(kind: BridgeActorKind.agent, id: kit.workspace.builtInAgent);

BridgePending pendingOf(
  PageKit kit,
  String action,
  String title, {
  List<String>? pages,
}) => BridgePending(
  action: action,
  at: DateTime.now().millisecondsSinceEpoch,
  actor: liquidAi(kit),
  title: title,
  pages: pages ?? [kit.page],
);

Future<void> announce(WidgetTester tester, PageKit kit) async {
  kit.fake.announce(const BridgeResource(kind: BridgeResourceKind.reviews));
  await tester.pumpAndSettle();
}

Future<PageKit> _reviewedTwoViews(WidgetTester tester) async {
  final kit = PageKit();
  await kit.show(tester, [const TextPart('Groceries'), TablePart(expenses)]);
  final table = kit.fake.views[kit.page]![1];
  kit.fake.views[kit.page]!.add(
    BridgeView(
      id: 'table-second-view',
      block: table.block,
      title: table.title,
      kind: table.kind,
      tabs: const [],
    ),
  );
  kit.fake.announce(
    BridgeResource(kind: BridgeResourceKind.views, page: kit.page),
  );
  kit.fake.pending.add(pendingOf(kit, 'a2', 'Changed a cell of “Expenses”'));
  kit.fake.reviewMarksOf[kit.page] = BridgeReviewMarks(
    created: null,
    marks: [
      BridgeReviewMark(
        kind: BridgeReviewMarkKind.row,
        action: 'a2',
        block: table.block,
        row: 'r1',
      ),
    ],
  );
  await announce(tester, kit);
  return kit;
}

void main() {
  testWidgets('an agent’s changes are marked on the Page, stepped through on '
      'the review bar and kept', (tester) async {
    final kit = PageKit();
    await kit.show(tester, [const TextPart('Groceries'), TablePart(expenses)]);
    final text = kit.fake.views[kit.page]![0].block;
    final table = kit.fake.views[kit.page]![1].block;
    kit.fake.pending.addAll([
      pendingOf(kit, 'a2', 'Changed a cell of “Expenses”'),
      pendingOf(kit, 'a1', 'Added a Text Block'),
    ]);
    kit.fake.reviewMarksOf[kit.page] = BridgeReviewMarks(
      created: null,
      marks: [
        BridgeReviewMark(
          kind: BridgeReviewMarkKind.block,
          action: 'a1',
          block: text,
        ),
        BridgeReviewMark(
          kind: BridgeReviewMarkKind.cell,
          action: 'a2',
          block: table,
          row: 'r1',
          field: 'amount',
        ),
        BridgeReviewMark(
          kind: BridgeReviewMarkKind.removed,
          action: 'a2',
          block: table,
        ),
      ],
    );
    await announce(tester, kit);

    expect(find.byKey(Key('review mark $text')), findsOneWidget);
    expect(find.byKey(const Key('review cell r1 amount')), findsOneWidget);
    expect(find.text('1 row removed by Tide'), findsOneWidget);
    expect(find.text('1 of 2'), findsOneWidget);
    expect(find.byTooltip('Changed a cell of “Expenses”'), findsOneWidget);

    await tester.tap(find.byKey(const Key('review next')));
    await tester.pumpAndSettle();
    expect(find.text('2 of 2'), findsOneWidget);
    expect(find.byTooltip('Added a Text Block'), findsOneWidget);

    kit.fake.pending.insert(0, pendingOf(kit, 'a3', 'Added a row'));
    await announce(tester, kit);
    expect(find.text('3 of 3'), findsOneWidget);
    expect(find.byTooltip('Added a Text Block'), findsOneWidget);
    kit.fake.pending.removeAt(0);
    await announce(tester, kit);

    await tester.tap(find.byKey(const Key('review keep')));
    await tester.pumpAndSettle();
    expect(kit.fake.kept, [
      ['a1'],
    ]);
    expect(find.byKey(Key('review mark $text')), findsNothing);
    expect(find.text('1 of 1'), findsOneWidget);

    await tester.tap(find.text('Keep all on Page'));
    await tester.pumpAndSettle();
    expect(kit.fake.kept.last, ['a2']);
    expect(find.byKey(const Key('review bar')), findsNothing);
    expect(find.byKey(const Key('review cell r1 amount')), findsNothing);
  });

  testWidgets('each change shows its number beside it in violet, the current '
      'one bold', (tester) async {
    final kit = PageKit();
    await kit.show(tester, [const TextPart('Groceries'), TablePart(expenses)]);
    final text = kit.fake.views[kit.page]![0].block;
    final table = kit.fake.views[kit.page]![1].block;
    kit.fake.pending.addAll([
      pendingOf(kit, 'a2', 'Changed a cell of “Expenses”'),
      pendingOf(kit, 'a1', 'Added a Text Block'),
    ]);
    kit.fake.reviewMarksOf[kit.page] = BridgeReviewMarks(
      created: null,
      marks: [
        BridgeReviewMark(
          kind: BridgeReviewMarkKind.block,
          action: 'a1',
          block: text,
        ),
        BridgeReviewMark(
          kind: BridgeReviewMarkKind.cell,
          action: 'a2',
          block: table,
          row: 'r1',
          field: 'amount',
        ),
      ],
    );
    await announce(tester, kit);

    Text number(int n) => tester.widget<Text>(
      find.descendant(
        of: find.byKey(ValueKey('review number $n')),
        matching: find.text('$n'),
      ),
    );
    final violet = Theme.of(
      tester.element(find.byKey(const ValueKey('review number 1'))),
    ).extension<WsTheme>()!.palette.tide;
    expect(number(1).style?.color, violet);
    expect(number(1).style?.fontWeight, WsMetrics.fwBold);
    expect(number(2).style?.fontWeight, FontWeight.w600);

    await tester.tap(find.byKey(const Key('review next')));
    await tester.pumpAndSettle();
    expect(number(1).style?.fontWeight, FontWeight.w600);
    expect(number(2).style?.fontWeight, WsMetrics.fwBold);
  });

  testWidgets('the review popup opens under the current change and waits at '
      'the Page foot while the change is out of view', (tester) async {
    final kit = PageKit();
    await kit.show(tester, [
      const TextPart('Groceries'),
      TablePart(expenses),
      for (var line = 0; line < 40; line++) TextPart('Line $line'),
    ]);
    final views = kit.fake.views[kit.page]!;
    final text = views[0];
    final table = views[1].block;
    kit.fake.pending.addAll([
      pendingOf(kit, 'a2', 'Changed a cell of “Expenses”'),
      pendingOf(kit, 'a1', 'Added a Text Block'),
    ]);
    kit.fake.reviewMarksOf[kit.page] = BridgeReviewMarks(
      created: null,
      marks: [
        BridgeReviewMark(
          kind: BridgeReviewMarkKind.block,
          action: 'a1',
          block: text.block,
        ),
        BridgeReviewMark(
          kind: BridgeReviewMarkKind.cell,
          action: 'a2',
          block: table,
          row: 'r1',
          field: 'amount',
        ),
      ],
    );
    await announce(tester, kit);
    final popup = find.byKey(const Key('review bar'));

    expect(
      tester.getRect(popup).top,
      tester.getRect(find.byKey(const ValueKey('row r1'))).bottom,
    );

    await tester.tap(find.byKey(const Key('review next')));
    await tester.pumpAndSettle();
    expect(
      tester.getRect(popup).top,
      tester.getRect(find.byKey(ValueKey(text.id))).bottom,
    );

    final page = find
        .ancestor(
          of: find.byKey(ValueKey(text.id)),
          matching: find.byType(CustomScrollView),
        )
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
    final kit = PageKit();
    await kit.show(tester, [
      const TextPart('Groceries'),
      for (var line = 0; line < 2400; line++) TextPart('Line $line'),
    ]);
    final views = kit.fake.views[kit.page]!;
    final first = views.first;
    kit.fake.pending.add(pendingOf(kit, 'a1', 'Added a Text Block'));
    kit.fake.reviewMarksOf[kit.page] = BridgeReviewMarks(
      created: null,
      marks: [
        BridgeReviewMark(
          kind: BridgeReviewMarkKind.block,
          action: 'a1',
          block: first.block,
        ),
      ],
    );
    await announce(tester, kit);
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
    final windows = (views.length / windowItems).ceil();
    kit.fake.viewReadLimit = 2 * windows;

    for (var step = 1; step <= 26; step++) {
      controller.jumpTo(controller.position.maxScrollExtent * step / 26);
      await tester.pumpAndSettle();
    }
    final settled = kit.fake.viewReads;
    await tester.pumpAndSettle();
    expect(kit.fake.viewReads, settled);
    expect(settled, lessThanOrEqualTo(2 * windows));
    expect(tester.takeException(), isNull);
  });

  testWidgets('two Views of one Table with a reviewed row anchor the review '
      'popup once, under the row of the first View', (tester) async {
    await _reviewedTwoViews(tester);
    expect(tester.takeException(), isNull);
    expect(
      tester.getRect(find.byKey(const Key('review bar'))).top,
      tester.getRect(find.byKey(const ValueKey('row r1')).first).bottom,
    );
  });

  testWidgets('deleting the View the review popup is anchored to moves it to '
      'the other View of that Table', (tester) async {
    final kit = await _reviewedTwoViews(tester);
    kit.fake.views[kit.page]!.removeAt(1);
    kit.fake.announce(
      BridgeResource(kind: BridgeResourceKind.views, page: kit.page),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(
      tester.getRect(find.byKey(const Key('review bar'))).top,
      tester.getRect(find.byKey(const ValueKey('row r1'))).bottom,
    );
  });

  testWidgets('hovering a changed Block shows what changed it and when', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('Groceries')]);
    final text = kit.fake.views[kit.page]![0];
    kit.fake.pending.add(pendingOf(kit, 'a1', 'Added a Text Block'));
    kit.fake.reviewMarksOf[kit.page] = BridgeReviewMarks(
      created: null,
      marks: [
        BridgeReviewMark(
          kind: BridgeReviewMarkKind.block,
          action: 'a1',
          block: text.block,
        ),
      ],
    );
    await announce(tester, kit);

    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(find.byKey(ValueKey(text.id))));
    await tester.pump(const Duration(seconds: 2));
    expect(find.textContaining('Changed by'), findsOneWidget);
  });

  testWidgets('Revert on the review bar reverts the shown change, and a '
      'refused one says why', (tester) async {
    final kit = PageKit(statusBar: true);
    await kit.show(tester, const [TextPart('Groceries')]);
    final text = kit.fake.views[kit.page]![0].block;
    kit.fake.pending.add(pendingOf(kit, 'a1', 'Added a Text Block'));
    kit.fake.reviewMarksOf[kit.page] = BridgeReviewMarks(
      created: null,
      marks: [
        BridgeReviewMark(
          kind: BridgeReviewMarkKind.block,
          action: 'a1',
          block: text,
        ),
      ],
    );
    await announce(tester, kit);

    await tester.tap(find.byKey(const Key('review revert')));
    await tester.pumpAndSettle();
    expect(kit.fake.reverted, [
      ['a1'],
    ]);

    kit.fake.revertOutcome = const BridgeReverted(
      conflict: true,
      purged: false,
      laterTitle: 'Edited text on “Budget”',
    );
    await tester.tap(find.byKey(const Key('review revert')));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('“Edited text on “Budget”” changed it later'),
      findsOneWidget,
    );
  });

  testWidgets('the sidebar counts each Page’s changes to review', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('Groceries')]);
    kit.fake.pending.addAll([
      pendingOf(kit, 'a2', 'Changed a cell'),
      pendingOf(kit, 'a1', 'Added a row'),
    ]);
    await announce(tester, kit);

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
    final kit = PageKit();
    await kit.show(tester, const [TextPart('Vendors')]);
    kit.fake.pending.add(pendingOf(kit, 'a1', 'Created the Page “Vendors”'));
    kit.fake.reviewMarksOf[kit.page] = const BridgeReviewMarks(
      created: 'a1',
      marks: [],
    );
    await announce(tester, kit);

    expect(find.textContaining('Tide created this Page'), findsOneWidget);
    expect(find.byKey(const Key('review bar')), findsNothing);
    await tester.tap(find.byKey(const Key('review banner keep')));
    await tester.pumpAndSettle();
    expect(kit.fake.kept, [
      ['a1'],
    ]);
    expect(find.textContaining('Tide created this Page'), findsNothing);
  });

  testWidgets('History filters to agents and to what is left to review, and '
      'keeps an entry', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.entries
      ..add(
        entry(
          'e2',
          'Added a row to “Expenses”',
          actor: liquidAi(kit),
          toReview: true,
        ),
      )
      ..add(entry('e1', 'Changed a cell', actor: liquidAi(kit), keptBy: you))
      ..add(entry('e0', 'Edited text on “Budget”'));
    kit.fake.pending.add(pendingOf(kit, 'e2', 'Added a row to “Expenses”'));
    await tester.tap(find.byKey(const Key('sidebar history')));
    await tester.pumpAndSettle();

    expect(inHistory(find.text('To review')), findsWidgets);
    expect(inHistory(find.text('Kept by you')), findsOneWidget);

    await tester.tap(find.byKey(const Key('filter actor')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Agents').last);
    await tester.pumpAndSettle();
    expect(kit.fake.historyAsked.any((asked) => asked.agents), isTrue);
    expect(inHistory(find.text('Edited text on “Budget”')), findsNothing);

    await tester.tap(find.byKey(const Key('filter to review')));
    await tester.pumpAndSettle();
    expect(kit.fake.historyAsked.any((asked) => asked.toReview), isTrue);
    expect(inHistory(find.text('Changed a cell')), findsNothing);

    await tester.tap(inHistory(find.byKey(const Key('history keep'))));
    await tester.pumpAndSettle();
    expect(kit.fake.kept, [
      ['e2'],
    ]);
  });
}
