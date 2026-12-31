import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/workspace/undo_notice.dart';

import 'core_kit.dart';

BridgeLeft left({
  List<String> notices = const [],
  int cells = 0,
  int texts = 0,
  int blocks = 0,
  int hidden = 0,
  int views = 0,
  int appViews = 0,
  int purged = 0,
  bool unnamed = false,
}) => BridgeLeft(
  notices: notices,
  cells: cells,
  texts: texts,
  blocks: blocks,
  hidden: hidden,
  views: views,
  appViews: appViews,
  purged: purged,
  unnamed: unnamed,
);

void main() {
  test('what an Undo left is told in one short notice', () {
    expect(undoNotice(left()), isNull);
    expect(
      [
        left(notices: ['Later Role settings stay.']),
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
        'Later Role settings stay.',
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
    expect(undoNotice(left(), went: const [], done: null), isNull);
    expect(
      undoNotice(left(), went: [went.first], done: null),
      'Gone with it: 0: a.',
    );
    expect(
      undoNotice(left(cells: 1, unnamed: true), went: went),
      'Reverted. 1 value was changed since and stays. '
      'Gone with it: 0: a; 1 (by others); '
      '${[for (var at = 2; at < 20; at++) at].join('; ')}; and 2 more. '
      'More may be gone than Liquid can name.',
    );
  });

  testWidgets('Undo and Revert tell what they hide of others', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [TextPart('May')]);
    final told = <String>[];
    kit.workspace.notify = (level, text, {undo, open, openLabel, until}) =>
        told.add(text);
    kit.core.allowAgent();
    final area = kit.core.areas.single.id;
    final made = kit.change(mutation(.createPage, area: area, text: 'Rome'));
    kit.core.agent('page new', {'title': 'Packing', 'under': made.page});
    await kit.workspace.undo();
    await kit.workspace.redo();
    await kit.workspace.revertChanges([made.action]);
    expect(told, [
      '1 change by others is hidden with it.',
      'Reverted. Gone with it: Created the Page “Packing” (by others).',
    ]);
  });
}
