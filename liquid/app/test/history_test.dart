import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/settings_page.dart';
import 'package:liquid/src/workspace/page_icon.dart';

import 'fake_workspace.dart';
import 'page_kit.dart';
import 'focus_kit.dart';

const you = BridgeActor(kind: BridgeActorKind.person, id: 'benni');

BridgeEntry entry(
  String id,
  String title, {
  String? page,
  bool revertable = true,
  bool undone = false,
  bool purged = false,
  String? deletedTable,
  String? deletedPage,
  String? deletedSource,
  BridgeActor actor = you,
  BridgeActor? approver,
}) => BridgeEntry(
  actions: [id],
  at: DateTime.now().millisecondsSinceEpoch,
  actor: actor,
  approver: approver,
  origin: BridgeOrigin.app,
  allowedBy: 'Can manage',
  title: title,
  page: page,
  undone: undone,
  revertable: revertable,
  purged: purged,
  deletedTable: deletedTable,
  deletedPage: deletedPage,
  deletedSource: deletedSource,
);

Finder inHistory(Finder finder) =>
    find.descendant(of: find.byKey(const Key('history')), matching: finder);

void withVersions(PageKit kit) {
  final now = DateTime.now().millisecondsSinceEpoch;
  kit.fake.versionsOf[kit.page] = [
    BridgeVersion(after: 'v2', at: now, actor: you, savePoint: false),
    BridgeVersion(after: 'v1', at: now - 600000, actor: you, savePoint: true),
  ];
}

FakeWorkspace copyOf(PageKit kit, String text, [void Function()? onDispose]) =>
    _Watch(onDispose)
      ..areas.addAll(kit.fake.areas)
      ..pages.addAll(kit.fake.pages)
      ..views.addAll(kit.fake.views)
      ..paraStyles.addAll(kit.fake.paraStyles)
      ..texts.addAll({
        for (final view in kit.fake.views[kit.page]!)
          if (view.kind == BridgeBlockKind.section) view.block: marker + text,
      });

class _Watch extends FakeWorkspace {
  _Watch(this.onDispose);

  final void Function()? onDispose;

  @override
  void dispose() {
    onDispose?.call();
    super.dispose();
  }
}

void main() {
  testWidgets('History lists the Workspace\'s entries by day and reverts '
      'one after asking', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.entries
      ..add(entry('a2', 'Changed a cell of “Expenses”', page: kit.page))
      ..add(entry('a1', 'Edited text on “Budget”', undone: true))
      ..add(
        entry(
          'a0',
          'Edited text · content deleted for good',
          revertable: false,
          purged: true,
        ),
      );
    await tap(tester, find.byKey(const Key('sidebar history')));
    expect(inHistory(find.text('Today')), findsOneWidget);
    expect(inHistory(find.text('Changed a cell of “Expenses”')), findsWidgets);
    expect(inHistory(find.text('Undone')), findsOneWidget);

    await tap(
      tester,
      inHistory(find.text('Edited text · content deleted for good')),
    );
    expect(
      find.textContaining('Its content was deleted for good'),
      findsOneWidget,
    );
    await tap(
      tester,
      inHistory(find.text('Changed a cell of “Expenses”')).first,
    );
    await tap(tester, find.text('Revert…'));
    expect(find.text('Revert “Changed a cell of “Expenses””?'), findsOneWidget);
    await tap(tester, find.text('Revert'));
    expect(kit.fake.reverted.single, ['a2']);

    kit.fake.revertOutcome = const BridgeReverted(
      conflict: true,
      purged: false,
    );
    await tap(tester, find.text('Revert…'));
    await tap(tester, find.text('Revert'));
    expect(find.textContaining('cannot be reverted cleanly'), findsOneWidget);
    await tap(tester, find.text('Restore version…'));
    expect(find.byKey(const Key('page history')), findsOneWidget);
  });

  testWidgets(
    'an approved Proposal names its agent for you and the person who approved it',
    (tester) async {
      final kit = PageKit();
      await kit.show(tester, const [TextPart('October')]);
      kit.fake.entries.add(
        entry(
          'p1',
          'Added the Page “Trips”',
          actor: BridgeActor(
            kind: BridgeActorKind.agent,
            id: kit.workspace.builtInAgent,
          ),
          approver: you,
        ),
      );
      await tap(tester, find.byKey(const Key('sidebar history')));

      expect(
        inHistory(find.text('Liquid AI for you, approved by you · App')),
        findsOneWidget,
      );
    },
  );

  testWidgets('an entry lists what it changed, Revert lists what comes back, '
      'and a refused revert names the later change', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.entries
      ..add(entry('a2', 'Changed a cell of “Expenses”', page: kit.page))
      ..add(entry('a1', 'Edited text on “Budget”', page: kit.page));
    kit.fake.changesOf['a1'] = const [
      BridgeObjectChange(
        kind: 'Text',
        name: 'Rent due',
        before: 'Rent',
        after: 'Rent due',
      ),
    ];
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text('Edited text on “Budget”')).first);
    expect(inHistory(find.text('Was: Rent')), findsOneWidget);
    expect(inHistory(find.text('Rent due')), findsWidgets);

    kit.fake.revertOutcome = const BridgeReverted(
      conflict: true,
      purged: false,
      laterAction: 'a2',
      laterTitle: 'Changed a cell of “Expenses”',
    );
    await tap(tester, find.text('Revert…'));
    expect(find.text('Comes back: Rent'), findsOneWidget);
    await tap(tester, find.text('Revert'));
    expect(
      find.textContaining('“Changed a cell of “Expenses”” changed it later'),
      findsOneWidget,
    );
    await tap(tester, find.text('Show the later change'));
    expect(
      find.descendant(
        of: find.byKey(const Key('history detail')),
        matching: find.text('Changed a cell of “Expenses”'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('⌘Z undoes your last change and ⇧⌘Z redoes it, also while '
      'typing', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    await tap(tester, section(0));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyZ);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyZ);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    expect((kit.fake.undos, kit.fake.redos), (1, 1));
  });

  testWidgets('⌘Z in a field whose typing is not yet a change undoes the '
      'typing, not History', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TablePart([])]);
    await tap(tester, find.byKey(const Key('table search')));
    final search = find.byKey(const Key('table search field'));
    await tester.enterText(search, 'r');
    await tester.pump(const Duration(milliseconds: 600));
    await tester.enterText(search, 'rent');
    await tester.pump(const Duration(milliseconds: 600));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyZ);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    expect(kit.fake.undos, 0);
    expect(tester.widget<TextField>(search).controller!.text, 'r');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('Page history shows a version read-only, restores it and '
      'deletes the earlier versions after asking', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    withVersions(kit);
    kit.fake.versionAt['v1'] = copyOf(kit, 'May');
    final text = kit.fake.views[kit.page]!.first.block;
    kit.fake.marksAt['v1'] = BridgeVersionMarks(
      returning: const [],
      changing: [text],
      leaving: 1,
    );
    Finder shown(String text) => find.descendant(
      of: find.byKey(const Key('page history')),
      matching: sectionText(text),
    );
    await tap(tester, find.byTooltip('Page history'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('page history')), findsOneWidget);
    expect(find.text('Save point'), findsOneWidget);
    expect(shown('October'), findsOneWidget);

    await tap(tester, find.text('Save point'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(kit.fake.previewed.last, (kit.page, 'v1'));
    expect(shown('October'), findsNothing);
    expect(shown('May'), findsOneWidget);
    expect(find.textContaining('read-only'), findsOneWidget);
    expect(find.byKey(ValueKey('mark $text')), findsOneWidget);
    expect(find.text('Changes back to this version'), findsOneWidget);
    expect(
      find.textContaining('restoring removes 1 Block added since'),
      findsOneWidget,
    );
    expect(find.byTooltip('Page history'), findsOneWidget);
    await tap(tester, find.text('Restore version'));
    expect(kit.fake.restored.single, (kit.page, 'v1'));

    await tap(tester, find.byKey(const Key('page history actions')));
    await tap(tester, find.text('Delete earlier versions…'));
    expect(
      find.text('Delete the earlier versions of “Untitled”?'),
      findsOneWidget,
    );
    await tap(tester, find.text('Delete earlier versions'));
    expect(kit.fake.purged.single, (kit.page, null, null));
  });

  testWidgets('a version shows its Media Blocks without reading their files', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [
      MediaPart('map.png', [137, 80, 78, 71]),
    ]);
    withVersions(kit);
    final before = kit.fake.attachmentReads.length;
    expect(before, greaterThan(0), reason: 'the Page itself shows the image');
    await tap(tester, find.byTooltip('Page history'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(kit.fake.attachmentReads.length, before);
    expect(
      find.descendant(
        of: find.byKey(const Key('page history')),
        matching: find.textContaining('map.png'),
      ),
      findsWidgets,
    );
  });

  testWidgets('Restore waits until the chosen version is shown', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    withVersions(kit);
    kit.fake.versionAt['v1'] = copyOf(kit, 'May');
    await tap(tester, find.byTooltip('Page history'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();

    await tester.tap(find.text('Save point'));
    await tester.pump();
    await tester.tap(find.text('Restore version'));
    await tester.pump();
    expect(kit.fake.restored, isEmpty);

    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byKey(const Key('page history')),
        matching: sectionText('May'),
      ),
      findsOneWidget,
    );
    await tester.tap(find.text('Restore version'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(kit.fake.restored.single, (kit.page, 'v1'));
  });

  testWidgets('picking another Page history version disposes the old preview '
      'only after its Page has left the screen', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    withVersions(kit);
    final juneText = find.descendant(
      of: find.byKey(const Key('page history')),
      matching: sectionText('June'),
    );
    bool? juneShown;
    kit.fake.versionAt['v2'] = copyOf(
      kit,
      'June',
      () => juneShown = juneText.evaluate().isNotEmpty,
    );
    kit.fake.versionAt['v1'] = copyOf(kit, 'May');
    await tap(tester, find.byTooltip('Page history'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();

    await tester.runAsync(() => tester.tap(find.text('Save point')));
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 600)),
    );
    await tester.pumpAndSettle();
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 600)),
    );
    expect(juneShown, isFalse);
  });

  testWidgets('a deleted Table\'s entry deletes it for good after asking, and '
      'a Table\'s menu deletes its earlier versions', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TablePart([])]);
    final table = kit.fake.databases.keys.single;
    kit.fake.entries.add(
      entry('d1', 'Deleted the Table “Bills”', deletedTable: 'bills'),
    );
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text('Deleted the Table “Bills”')).first);
    await tap(tester, find.text('Delete for good…'));
    await tap(tester, find.text('Delete for good'));
    expect(kit.fake.purged.single, (null, 'bills', null));

    await tap(tester, find.byTooltip('Close'));
    kit.workspace.openTable(table);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Delete earlier versions…'));
    await tap(tester, find.text('Delete earlier versions'));
    expect(kit.fake.purged.last, (null, table, null));
  });

  testWidgets('a deleted Page\'s entry deletes it for good after asking', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.entries.add(
      entry('d2', 'Deleted the Page “Trip”', deletedPage: kit.page),
    );
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text('Deleted the Page “Trip”')).first);
    await tap(tester, find.text('Delete for good…'));
    await tap(tester, find.text('Delete for good'));
    expect(kit.fake.purged.single, (kit.page, null, null));
  });

  testWidgets('a removed Source\'s entry deletes its name and path for good '
      'after asking', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.entries.add(
      entry('d3', 'Removed the Source “Bank”', deletedSource: 'bank'),
    );
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text('Removed the Source “Bank”')).first);
    await tap(tester, find.text('Delete for good…'));
    await tap(tester, find.text('Delete for good'));
    expect(kit.fake.purged.single, (null, null, 'bank'));
  });

  testWidgets('the Page filter lists each Page with its icon', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    await kit.workspace.setPageIcon(kit.page, '💰');
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, find.byKey(const Key('filter page')));
    expect(
      find.descendant(of: find.byType(Menu), matching: find.byType(PageIcon)),
      findsOneWidget,
    );
  });

  testWidgets('a closed shell stops following Workspace History', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.comma);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    expect(find.byType(SettingsPage), findsOneWidget);

    await tester.pumpWidget(const SizedBox());
    kit.workspace.history.value = (block: null, name: '');
  });
}
