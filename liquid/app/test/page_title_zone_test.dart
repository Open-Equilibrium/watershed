import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/icons.dart';

import 'agent_review_test.dart' show announce, liquidAi;
import 'history_test.dart' show entry;
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  double fromHeader(WidgetTester tester, Finder finder) =>
      tester.getTopLeft(finder).dy -
      tester.getTopLeft(find.byKey(const Key('page-header'))).dy;

  testWidgets('under its title a Page says when and by whom it was last '
      'edited, and its first Block starts 148 px below the header top', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Groceries')]);
    final first = find.byKey(ValueKey(kit.fake.views[kit.page]![0].id));
    expect(find.textContaining('Edited'), findsNothing);
    expect(fromHeader(tester, first), 128);

    final today = DateTime.now();
    final at = DateTime(today.year, today.month, today.day, 9, 5);
    kit.fake.entries.add(
      BridgeEntry(
        actions: const ['e1'],
        at: at.millisecondsSinceEpoch,
        actor: liquidAi(kit),
        origin: BridgeOrigin.app,
        allowedBy: 'Can manage',
        title: 'Edited text',
        page: kit.page,
        undone: false,
        revertable: true,
        purged: false,
        toReview: false,
      ),
    );
    await announce(tester, kit);
    await tester.pump(const Duration(seconds: 1));

    expect(
      find.text('Edited 09:05 by Tide', findRichText: true),
      findsOneWidget,
    );
    expect(tester.getSize(find.byKey(const Key('page-header'))).height, 44);
    expect(fromHeader(tester, find.byKey(const Key('page-title'))), 78);
    expect(fromHeader(tester, first), 148);

    kit.fake.entries.insert(0, entry('e2', 'Edited text', page: kit.page));
    await announce(tester, kit);
    await tester.pump(const Duration(seconds: 1));
    expect(find.textContaining('by you', findRichText: true), findsOneWidget);
  });

  testWidgets('a Table cell edit updates the Edited line once the write '
      'settles', (tester) async {
    await kit.show(tester, [const TextPart('Groceries'), TablePart(expenses)]);
    await tester.pump(const Duration(seconds: 2));
    expect(find.textContaining('Edited'), findsNothing);
    kit.fake.entries.insert(
      0,
      entry('e2', 'Ticked a box', page: kit.page, actor: liquidAi(kit)),
    );
    await tester.tap(kit.inTable(find.byKey(const ValueKey('cell r2 paid'))));
    await tester.pumpAndSettle();
    await key(tester, LogicalKeyboardKey.space);
    await tester.pump(const Duration(seconds: 1));
    expect(find.textContaining('by Tide', findRichText: true), findsOneWidget);
  });

  testWidgets('a Block change and a rename each update the Edited line once '
      'the writes settle', (tester) async {
    await kit.show(tester, [const TextPart('Groceries'), TablePart(expenses)]);
    final area = kit.workspace.areaOfPage(kit.page)!;

    kit.fake.entries.insert(0, entry('e3', 'Added a Block', page: kit.page));
    kit.fake.announce(
      BridgeResource(kind: BridgeResourceKind.views, page: kit.page),
    );
    await tester.pump(const Duration(seconds: 1));
    expect(find.textContaining('by you', findRichText: true), findsOneWidget);

    kit.fake.entries.insert(
      0,
      entry('e4', 'Renamed', page: kit.page, actor: liquidAi(kit)),
    );
    kit.fake.announce(
      BridgeResource(
        kind: BridgeResourceKind.pages,
        area: area,
        page: kit.page,
      ),
    );
    await tester.pump(const Duration(seconds: 1));
    expect(find.textContaining('by Tide', findRichText: true), findsOneWidget);
  });

  testWidgets('opening a Page reads its history at once, without waiting '
      'for writes to settle', (tester) async {
    await kit.show(tester, const [TextPart('Groceries')]);
    expect(kit.fake.historyAsked, hasLength(1));
  });

  testWidgets('a burst of writes to the Page reads its history once, after the '
      'burst settles', (tester) async {
    await kit.show(tester, const [TextPart('Groceries')]);
    final before = kit.fake.historyAsked.length;
    for (var write = 0; write < 5; write++) {
      kit.fake.announce(
        BridgeResource(kind: BridgeResourceKind.views, page: kit.page),
      );
    }
    await tester.pump(const Duration(milliseconds: 500));
    expect(kit.fake.historyAsked.length, before);
    await tester.pump(const Duration(seconds: 1));
    expect(kit.fake.historyAsked.length, before + 1);
  });

  testWidgets('Add icon sits above the title with a neutral glyph, shows on '
      'hover, and the title does not move', (tester) async {
    await kit.show(tester, const [TextPart('Groceries')]);
    await tester.tap(find.byKey(const Key('page-title')));
    await typeIn(tester, 'Groceries');
    await tester.pumpAndSettle();
    final title = tester.getRect(find.byKey(const Key('page-title')));
    final add = find.byKey(const Key('add page icon'));
    expect(tester.getRect(add).bottom, lessThanOrEqualTo(title.top));
    expect(
      tester
          .widget<Icon>(find.descendant(of: add, matching: find.byType(Icon)))
          .icon,
      isNot(LucideIcons.sparkles),
    );
    double shown() => tester
        .widget<AnimatedOpacity>(
          find.ancestor(of: add, matching: find.byType(AnimatedOpacity)).first,
        )
        .opacity;
    expect(shown(), 0);
    final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await gesture.addPointer(location: Offset.zero);
    addTearDown(gesture.removePointer);
    await gesture.moveTo(tester.getCenter(find.byKey(const Key('page-title'))));
    await tester.pumpAndSettle();
    expect(shown(), 1);
    expect(tester.getRect(find.byKey(const Key('page-title'))), title);
  });
}
