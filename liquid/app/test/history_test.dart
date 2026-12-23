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
  bool quiet = false,
  BridgeActor? keptBy,
  List<BridgeSkippedStep> skipped = const [],
  String? stopped,
}) => BridgeEntry(
  actions: [id],
  cursor: id,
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
  quiet: quiet,
  keptBy: keptBy,
  skipped: skipped,
  stopped: stopped,
);

Finder inHistory(Finder finder) =>
    inside(find.byKey(const Key('history')), finder);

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

const refused = BridgeReverted(
  conflict: true,
  purged: false,
  laterAction: 'a2',
  laterTitle: 'Changed a cell of “Expenses”',
);

Future<PageKit> revertDialog(
  WidgetTester tester, {
  BridgeReverted? outcome,
  bool gated = false,
}) async {
  final kit = PageKit();
  await kit.show(tester, const [TextPart('October')]);
  if (outcome != null) {
    kit.fake.entries.add(
      entry('a2', 'Changed a cell of “Expenses”', page: kit.page),
    );
    kit.fake.revertOutcome = outcome;
  }
  kit.fake.entries.add(entry('a1', 'Edited text on “Budget”', page: kit.page));
  if (gated) kit.fake.revertGate = Completer<void>();
  await tap(tester, find.byKey(const Key('sidebar history')));
  await tap(tester, inHistory(find.text('Edited text on “Budget”')).first);
  await tap(tester, find.text('Revert…'));
  return kit;
}

void main() {
  testWidgets('a stopped run says why', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    const reason = 'its condition uses a field that was deleted';
    kit.fake.entries.add(
      entry('r1', 'Stopped “Route tickets”', stopped: reason),
    );
    await tap(tester, find.byKey(const Key('sidebar history')));
    expectOne(find.text('Its steps changed nothing: $reason'));
  });

  testWidgets('a run says which of its steps it skipped and why', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.entries.add(
      entry(
        'r1',
        'Ran “Route tickets”',
        skipped: const [
          BridgeSkippedStep(
            step: 2,
            what: 'show a notification',
            reason: 'only if “Priority” is “High”',
          ),
        ],
      ),
    );
    await tap(tester, find.byKey(const Key('sidebar history')));
    expectOne(inHistory(find.textContaining('skipped 1 step')));
    expectOne(
      find.text('Step 2, show a notification: only if “Priority” is “High”'),
    );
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

      expectOne(inHistory(find.text('Tide for you, approved by you · App')));
    },
  );

  testWidgets('a change that would have started an Automation says that it '
      'started none', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const []);
    kit.fake.entries.add(entry('q1', 'Set “Status” to Ready', quiet: true));
    await tap(tester, find.byKey(const Key('sidebar history')));
    expectOne(inHistory(find.textContaining(' · started no Automation')));
    expectOne(inHistory(find.textContaining('It started none.')));
  });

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
    expectOne(inHistory(find.text('Was: Rent')));
    expect(inHistory(find.text('Rent due')), findsWidgets);

    kit.fake.revertOutcome = refused;
    await tap(tester, find.text('Revert…'));
    expectOne(find.text('Comes back: Rent'));
    await tap(tester, find.text('Revert'));
    expectOne(
      find.textContaining('“Changed a cell of “Expenses”” changed it later'),
    );
    await tap(tester, find.text('Show the later change'));
    expectOne(
      inside(
        find.byKey(const Key('history detail')),
        find.text('Changed a cell of “Expenses”'),
      ),
    );
  });

  testWidgets('a refused revert fills its dialog when the answer arrives and '
      'restores the version its change was made on', (tester) async {
    final kit = await revertDialog(tester, outcome: refused, gated: true);
    await tester.tap(find.text('Revert'));
    await tester.pump();
    expectNone(find.text('Show the later change'));
    kit.fake.revertGate!.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Show the later change'));
    await tap(tester, find.text('Restore version…'));
    expectNone(find.text('Show the later change'));
    expect(kit.workspace.pageHistory.value, kit.page);
  });

  testWidgets('a revert dismissed while it loads still completes', (
    tester,
  ) async {
    final kit = await revertDialog(tester, gated: true);
    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open}) => notices.add(text);
    await tester.tap(find.text('Revert'));
    await tester.pump();
    await key(tester, LogicalKeyboardKey.escape);
    expectNone(find.text('Revert “Edited text on “Budget””?'));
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
    final kit = await revertDialog(tester, outcome: refused, gated: true);
    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open}) => notices.add(text);
    await tester.tap(find.text('Revert'));
    await tester.pump();
    await key(tester, LogicalKeyboardKey.escape);
    kit.fake.revertGate!.complete();
    await tester.pumpAndSettle();
    expect(kit.fake.reverted, [
      ['a1'],
    ]);
    expectNone(find.text('Show the later change'));
    expect(notices, [
      'It cannot be reverted cleanly: “Changed a cell of “Expenses”” changed '
          'it later. History can restore a version of the Page.',
    ]);
  });

  testWidgets(
    'a revert that goes through adds its undo and closes the dialog',
    (tester) async {
      final kit = await revertDialog(tester);
      await tap(tester, find.text('Revert'));
      expect(kit.fake.reverted, [
        ['a1'],
      ]);
      expectNone(find.text('Revert “Edited text on “Budget””?'));
    },
  );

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
    expectOne(
      inside(find.byKey(const Key('page history')), sectionText('May')),
    );
    await tester.tap(find.text('Restore version'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(kit.fake.restored.single, (kit.page, 'v1'));
  });

  Future<void> askToPurge(WidgetTester tester, Finder menu) async {
    await tap(tester, menu);
    await tap(tester, find.text('Delete earlier versions…'));
    expectOne(find.textContaining('Delete the earlier versions'));
  }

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
    await tap(tester, find.text('Cancel'));
    expect(kit.fake.purged, isEmpty);
    await tap(tester, find.text('Delete for good…'));
    await tap(tester, find.text('Delete for good'));
    expect(kit.fake.purged.single, (null, 'bills', null));

    await tap(tester, find.byTooltip('Close'));
    kit.workspace.openTable(table);
    await tester.pumpAndSettle();
    await askToPurge(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Cancel'));
    expect(kit.fake.purged, hasLength(1));
    await askToPurge(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Delete earlier versions'));
    expect(kit.fake.purged.last, (null, table, null));

    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open}) => notices.add(text);
    kit.fake.heldByLog = 'disk full';
    await askToPurge(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Delete earlier versions'));
    expect(notices, [
      'Liquid deleted the earlier versions, but the database log on this '
          'device still holds the content. Quit and reopen Liquid to clear '
          'the log: disk full',
    ]);
  });

  testWidgets('a Page\'s history deletes its earlier versions after asking', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    withVersions(kit);
    await tap(tester, find.byTooltip('Page history'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    final menu = find.byKey(const Key('page history actions'));
    await askToPurge(tester, menu);
    await tap(tester, find.text('Cancel'));
    expect(kit.fake.purged, isEmpty);
    await askToPurge(tester, menu);
    await tap(tester, find.text('Delete earlier versions'));
    expect(kit.fake.purged.single, (kit.page, null, null));
  });

  testWidgets('a closed shell stops following Workspace History', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.comma);
    expectOne(find.byType(SettingsPage));

    await tester.pumpWidget(const SizedBox());
    kit.workspace.history.value = (block: null, name: '', page: null);
  });
}
