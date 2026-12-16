import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/settings_page.dart';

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
  bool toReview = false,
  BridgeActor? keptBy,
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
  toReview: toReview,
  keptBy: keptBy,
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

  testWidgets('a refused revert fills its dialog when the answer arrives', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.entries
      ..add(entry('a2', 'Changed a cell of “Expenses”', page: kit.page))
      ..add(entry('a1', 'Edited text on “Budget”', page: kit.page));
    kit.fake.revertOutcome = const BridgeReverted(
      conflict: true,
      purged: false,
      laterAction: 'a2',
      laterTitle: 'Changed a cell of “Expenses”',
    );
    kit.fake.revertGate = Completer<void>();
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text('Edited text on “Budget”')).first);
    await tap(tester, find.text('Revert…'));
    await tester.tap(find.text('Revert'));
    await tester.pump();
    expect(find.text('Show the later change'), findsNothing);
    kit.fake.revertGate!.complete();
    await tester.pumpAndSettle();
    expect(find.text('Show the later change'), findsOneWidget);
  });

  testWidgets('a revert dismissed while it loads still completes', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.entries.add(
      entry('a1', 'Edited text on “Budget”', page: kit.page),
    );
    kit.fake.revertGate = Completer<void>();
    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open}) => notices.add(text);
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text('Edited text on “Budget”')).first);
    await tap(tester, find.text('Revert…'));
    await tester.tap(find.text('Revert'));
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Revert “Edited text on “Budget””?'), findsNothing);
    kit.fake.entries.insert(
      0,
      entry('r1', 'Reverted “Edited text on “Budget””', page: kit.page),
    );
    kit.fake.revertGate!.complete();
    await tester.pumpAndSettle();
    expect(kit.fake.reverted, [
      ['a1'],
    ]);
    expect(notices, isEmpty);
    expect(
      inHistory(find.text('Reverted “Edited text on “Budget””')),
      findsWidgets,
    );
  });

  testWidgets('a refused revert dismissed while it loads reports its conflict '
      'in the status bar', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.entries
      ..add(entry('a2', 'Changed a cell of “Expenses”', page: kit.page))
      ..add(entry('a1', 'Edited text on “Budget”', page: kit.page));
    kit.fake.revertOutcome = const BridgeReverted(
      conflict: true,
      purged: false,
      laterAction: 'a2',
      laterTitle: 'Changed a cell of “Expenses”',
    );
    kit.fake.revertGate = Completer<void>();
    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open}) => notices.add(text);
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text('Edited text on “Budget”')).first);
    await tap(tester, find.text('Revert…'));
    await tester.tap(find.text('Revert'));
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    kit.fake.revertGate!.complete();
    await tester.pumpAndSettle();
    expect(kit.fake.reverted, [
      ['a1'],
    ]);
    expect(find.text('Show the later change'), findsNothing);
    expect(notices, [
      'It cannot be reverted cleanly: “Changed a cell of “Expenses”” changed '
          'it later. History can restore a version of the Page.',
    ]);
  });

  testWidgets(
    'a revert that goes through adds its undo and closes the dialog',
    (tester) async {
      final kit = PageKit();
      await kit.show(tester, const [TextPart('October')]);
      kit.fake.entries.add(
        entry('a1', 'Edited text on “Budget”', page: kit.page),
      );
      await tap(tester, find.byKey(const Key('sidebar history')));
      await tap(tester, inHistory(find.text('Edited text on “Budget”')).first);
      await tap(tester, find.text('Revert…'));
      await tap(tester, find.text('Revert'));
      expect(kit.fake.reverted, [
        ['a1'],
      ]);
      expect(find.text('Revert “Edited text on “Budget””?'), findsNothing);
    },
  );

  testWidgets('a refused revert restores the version its change was made on', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.entries
      ..add(entry('a2', 'Changed a cell of “Expenses”', page: kit.page))
      ..add(entry('a1', 'Edited text on “Budget”', page: kit.page));
    kit.fake.revertOutcome = const BridgeReverted(
      conflict: true,
      purged: false,
      laterAction: 'a2',
      laterTitle: 'Changed a cell of “Expenses”',
    );
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text('Edited text on “Budget”')).first);
    await tap(tester, find.text('Revert…'));
    await tap(tester, find.text('Revert'));
    await tap(tester, find.text('Restore version…'));
    expect(find.text('Show the later change'), findsNothing);
    expect(kit.workspace.pageHistory.value?.page, kit.page);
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
    kit.workspace.history.value = (block: null, name: '', request: null);
  });
}
