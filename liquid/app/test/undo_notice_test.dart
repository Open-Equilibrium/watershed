import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart' show NoticeLevel;
import 'package:liquid/src/workspace/undo_notice.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

BridgeLeft left({
  int cells = 0,
  int texts = 0,
  int blocks = 0,
  int hidden = 0,
  int views = 0,
  int appViews = 0,
  int purged = 0,
  bool unnamed = false,
}) => BridgeLeft(
  cells: cells,
  texts: texts,
  blocks: blocks,
  hidden: hidden,
  views: views,
  appViews: appViews,
  purged: purged,
  unnamed: unnamed,
);

Future<String> tableOf(WidgetTester tester, CoreKit kit) async {
  await kit.show(tester, [const TextPart('May'), TablePart(expenses)]);
  return kit.core.tables.single.id;
}

List<String> noticesOf(CoreKit kit) {
  final told = <String>[];
  kit.workspace.notify = (level, text, {undo, open, openLabel, until}) {
    expect(level, NoticeLevel.info, reason: text);
    told.add(text);
  };
  return told;
}

void main() {
  test('what an Undo left is told in one short notice', () {
    expect(undoNotice(left()), isNull);
    expect(
      [
        left(cells: 1),
        left(cells: 3),
        left(texts: 2),
        left(blocks: 1),
        left(blocks: 2),
        left(hidden: 1),
        left(hidden: 3),
        left(views: 1),
        left(views: 2),
        left(appViews: 1),
        left(appViews: 2),
        left(purged: 1),
        left(purged: 2),
        left(cells: 1, hidden: 1),
      ].map((left) => undoNotice(left)),
      [
        '1 value was changed since and stays.',
        '3 values were changed since and stay.',
        'Text that was rewritten since stays.',
        'A Block stays, because others added to it.',
        '2 Blocks stay, because others added to them.',
        '1 change by others is hidden with it.',
        '3 changes by others are hidden with it.',
        'The View comes back when its Table is restored.',
        '2 Views come back when their Tables are restored.',
        'The View comes back when its App is restored.',
        '2 Views come back when their Apps are restored.',
        '1 item was deleted for good and stays gone.',
        '2 items were deleted for good and stay gone.',
        '1 value was changed since and stays. '
            '1 change by others is hidden with it.',
      ],
    );
    final went = [
      for (var at = 0; at < 22; at++)
        BridgeWent(
          title: '$at',
          byOthers: at == 1,
          words: at == 0 ? 'a' : null,
        ),
    ];
    expect(undoNotice(left(), went: const []), 'Reverted.');
    expect(
      undoNotice(left(cells: 1, unnamed: true), went: went),
      'Reverted. 1 value was changed since and stays. '
      'Gone with it: 0: a; 1 (by others); '
      '${[for (var at = 2; at < 20; at++) at].join('; ')}; and 2 more. '
      'More may be gone than Liquid can name.',
    );
  });

  testWidgets('Undo and Revert tell what they hide of others, Redo is silent', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, const [TextPart('May')]);
    final told = noticesOf(kit);
    kit.core.allowAgent();
    BridgeApplied shared(String title) {
      final area = kit.core.areas.single.id;
      final made = kit.change(mutation(.createPage, area: area, text: title));
      kit.core.agent('page new', {'title': 'Packing', 'under': made.page});
      return made;
    }

    const hidden = '1 change by others is hidden with it.';
    shared('Rome');
    await kit.workspace.undo();
    expect(told, [hidden]);
    await kit.workspace.redo();
    expect(told, [hidden]);
    final lisbon = shared('Lisbon');
    await kit.workspace.revertChanges([lisbon.action]);
    expect(told, [
      hidden,
      'Reverted. Gone with it: Created the Page “Packing” (by others).',
    ]);
  });

  testWidgets('Revert and Restore tell that a View waits for its Table', (
    tester,
  ) async {
    const waits = 'The View comes back when its Table is restored.';
    final kit = CoreKit();
    final table = await tableOf(tester, kit);
    final told = noticesOf(kit);
    kit.core.pass(const Duration(minutes: 10));
    final view = kit.core
        .viewsOf(kit.page)
        .firstWhere((view) => view.kind == .database);
    final removed = await kit.workspace.apply(
      mutation(.removeView, page: kit.page, view: view.id),
    );
    await kit.workspace.apply(mutation(.deleteTable, block: table));
    await kit.workspace.revertChanges([removed.action]);
    expect(told, ['Reverted. $waits']);

    await tap(tester, find.byTooltip('Page history'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Save point'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Restore version'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(kit.core.called('restore'), hasLength(1));
    expect(told, ['Reverted. $waits', waits]);
  });
}
