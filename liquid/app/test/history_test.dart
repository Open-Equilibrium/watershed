import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/role.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_page.dart';
import 'package:liquid/src/workspace/host_names.dart';
import 'package:liquid/src/workspace/field_panel.dart' show ShownKind;
import 'package:liquid/src/workspace/section/section_model.dart';
import 'package:liquid/src/workspace/value_change.dart';

import 'automations_test.dart' show addAutomation;
import 'core_kit.dart';
import 'core_workspace.dart' show canEdit;
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'row_agents_kit.dart';

Finder inHistory(Finder finder) =>
    inside(find.byKey(const Key('history')), finder);

extension on CoreKit {
  Future<void> budget(WidgetTester tester, List<Part> parts) async {
    await show(tester, parts);
    change(mutation(.renamePage, page: page, text: 'Budget'));
    later();
  }

  void later([Duration time = const Duration(seconds: 10)]) => core.pass(time);

  Future<void> twoVersions(WidgetTester tester) async {
    await show(tester, const [TextPart('May')]);
    later(const Duration(minutes: 10));
    change(
      mutation(
        .editSection,
        page: page,
        block: blockAt(0),
        edits: [edit(.splice, at: 1, end: 4, text: 'October')],
      ),
    );
  }

  void write(BridgeSectionEdit edit) {
    change(
      mutation(.editSection, page: page, block: blockAt(0), edits: [edit]),
    );
    later();
  }

  void styleTwice() {
    write(edit(.style, at: 0, style: .heading1));
    write(edit(.style, at: 0, style: .heading2));
  }

  void proposeOnly() {
    final role = change(
      mutation(
        .createRole,
        roleSetup: const BridgeRoleSetup(
          name: 'Can propose',
          grants: [
            BridgeGrant(
              kind: .workspace,
              allows: BridgeAllows(
                read: true,
                comment: false,
                propose: true,
                apply: false,
                approve: false,
                manage: false,
              ),
            ),
          ],
          sensitive: [],
        ),
      ),
    ).role!;
    final agent = core.bridge.builtInAgent();
    change(mutation(.setAgentRole, agent: agent, role: role));
    core.allowAgent(role: role);
  }

  Iterable<Object?> get reverted =>
      core.called('revert').map((args) => args['actions']);

  Iterable<(Object?, Object?, Object?)> get purged => core
      .called('purge')
      .map((args) => (args['page'], args['table'], args['source']));
}

const textEdited = 'Edited text on “Budget”';

Future<CoreKit> revertDialog(
  WidgetTester tester, {
  bool changedLater = false,
  bool gated = false,
}) async {
  final kit = CoreKit();
  await kit.budget(tester, const [TextPart('October')]);
  if (changedLater) {
    kit.styleTwice();
  } else {
    kit.write(edit(.insert, at: 8, text: ' 2026'));
  }
  if (gated) kit.core.holds['revert'] = Completer<void>();
  await tap(tester, find.byKey(const Key('sidebar history')));
  await tap(tester, inHistory(find.text(textEdited)).at(changedLater ? 1 : 0));
  await tap(tester, find.text('Revert…'));
  return kit;
}

void main() {
  Future<CoreKit> shownRun(
    WidgetTester tester, {
    bool typeChanged = false,
  }) async {
    final kit = CoreKit();
    await kit.show(tester, [TablePart(expenses)]);
    final (table, amount) = (kit.core.tables.single.id, kit.id('amount'));
    addAutomation(
      kit,
      'Flag large expenses',
      conditions: [
        BridgeFilter(
          field: amount,
          matches: .above,
          value: cell(.number, number: 500),
        ),
      ],
      steps: [
        const BridgeStep(kind: .notify, cells: [], message: 'Large'),
        BridgeStep(
          kind: .notify,
          cells: const [],
          message: 'Paid',
          onlyIf: [
            BridgeFilter(
              field: kit.id('name'),
              matches: .is_,
              value: cell(.text, text: 'Rent'),
            ),
          ],
        ),
      ],
    );
    if (typeChanged) {
      kit.change(
        mutation(.setFieldKind, block: table, field: amount, fieldKind: .text),
      );
    }
    kit.change(
      mutation(
        .setCell,
        block: table,
        row: kit.id(expenses.first.id),
        field: amount,
        cell: typeChanged
            ? cell(.text, text: '600')
            : cell(.number, number: 600),
      ),
    );
    await tap(tester, find.byKey(const Key('sidebar history')));
    return kit;
  }

  testWidgets('a stopped run says why', (tester) async {
    await shownRun(tester, typeChanged: true);
    expectOne(
      find.text(
        'Its steps changed nothing: its condition uses “Amount”, whose type '
        'was changed',
      ),
    );
  });

  testWidgets('a run says which of its steps it skipped and why', (
    tester,
  ) async {
    await shownRun(tester);
    expectOne(inHistory(find.textContaining('skipped 1 step')));
    expectOne(
      find.text('Step 2, show a notification: only if “Name” is “Rent”'),
    );
  });

  testWidgets(
    'an approved Proposal names its agent for you and the person who approved it',
    (tester) async {
      final kit = CoreKit();
      await kit.show(tester, const [TextPart('October')]);
      kit.proposeOnly();
      final proposed = kit.core.agent('page new', {'title': 'Trips'}) as Map;
      await kit.workspace.workspace.approve(
        proposal: proposed['proposal'] as String,
      );
      await tap(tester, find.byKey(const Key('sidebar history')));

      expectOne(inHistory(find.text('Tide for you, approved by you · App')));
    },
  );

  testWidgets('an agent on a linked host is named with its host, also after '
      'the host was unlinked', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [TablePart([], fields: assigningFields)]);
    final core = kit.core..link(desk);
    AssigningTable(core, kit.blockAt(0))
      ..automate(assignOf(hostName: 'Build server', role: canEdit))
      ..accept('r1', 'thread-1', over: 'link of $desk');
    core.agent('row add', {'table': 'Expenses'}, over: 'link of $desk');
    await tap(tester, find.byKey(const Key('sidebar history')));
    expectOne(inHistory(find.text('An agent on Build server for you · CLI')));

    core.unlink(desk);
    await tester.pumpAndSettle();
    final by = inHistory(
      find.text('An agent on Build server (no longer linked) for you · CLI'),
    );
    expectOne(by);
    expectOne(
      find.ancestor(
        of: by,
        matching: find.byWidgetPredicate(
          (widget) => widget is Tooltip && widget.message == 'Host ID: $desk',
        ),
      ),
    );
  });

  testWidgets('a linked host that shares its name is told apart by its '
      'address, and names no agent of its own', (tester) async {
    final host = FakeAgentHost()
      ..agentList = [agentOf('others', id: 'other-agents', title: 'Tide')];
    final state = SessionState(null);
    await state.addHost('build-box', host);
    final kit = CoreKit();
    await kit.show(tester, const [
      TablePart([], fields: assigningFields),
    ], session: state);
    final core = kit.core..link(desk);
    AssigningTable(core, kit.blockAt(0))
      ..automate(assignOf(hostName: 'Build server', role: canEdit))
      ..accept('r1', 'thread-1', over: 'link of $desk');
    core.agent('row add', {'table': 'Expenses'}, over: 'link of $desk');
    await tap(tester, find.byKey(const Key('sidebar history')));
    void isNamed(String name) =>
        expectOne(inHistory(find.text('$name for you · CLI')));
    isNamed('An agent on Build server');

    core.link('env-other', name: ' build  Server ');
    await tester.pumpAndSettle();
    isNamed('An agent on “Build server” at address $desk');
    core.unlink(desk);
    await tester.pumpAndSettle();
    isNamed('An agent on “Build server” at address $desk (no longer linked)');
  });

  testWidgets('a linked host without a usable name is known by its address', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, const [TablePart([], fields: assigningFields)]);
    final core = kit.core..link(desk, name: '“”');
    AssigningTable(core, kit.blockAt(0))
      ..automate(assignOf(hostName: '“”', role: canEdit))
      ..accept('r1', 'thread-1', over: 'link of $desk');
    core.agent('row add', {'table': 'Expenses'}, over: 'link of $desk');
    await tap(tester, find.byKey(const Key('sidebar history')));
    expectOne(inHistory(find.text('An agent on $desk for you · CLI')));
  });

  testWidgets('a name that imitates another host stands beside its address', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, const [TablePart([])]);
    final shown = kit.workspace.hostShown;
    kit.core
      ..link('real', name: 'Build server')
      ..link('fake', name: 'any');
    await tester.pumpAndSettle();
    for (final name in [
      'Build server',
      'build  server at real',
      '“Build server” at real',
      'Mine at REAL',
      'Attic (no longer linked)',
      'This Mac 2',
    ]) {
      kit.core.link('fake', name: name);
      await tester.pumpAndSettle();
      final plain = name.replaceAll(RegExp('[“”]'), '');
      expect(
        shown('fake', name),
        '“${plain.replaceAll('  ', ' ')}” at \u2068fake\u2069',
      );
      expect(shown('real', 'Build server'), isNot(shown('fake', name)));
    }
    final long = 'Build server${' and on' * 9}';
    kit.core.link('fake', name: long);
    await tester.pumpAndSettle();
    expect(
      shown('fake', long),
      '“${long.substring(0, 40)}…” at \u2068fake\u2069',
    );
    kit.core.link('fake', name: 'Attic');
    await tester.pumpAndSettle();
    expect(shown('fake', 'Attic'), 'Attic');
  });

  testWidgets('a change that would have started an Automation says that it '
      'started none', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.core.tables.single.id;
    addAutomation(kit, 'Flag expenses');
    kit.core
      ..allowAgent()
      ..agent('row set', {
        'table': table,
        'rows': [kit.id(expenses.first.id)],
        'set': ['Amount=600'],
      });
    await tap(tester, find.byKey(const Key('sidebar history')));
    expectOne(inHistory(find.textContaining(' · started no Automation')));
    expectOne(inHistory(find.textContaining('It started none.')));
  });

  testWidgets('a value that is gone or new stands alone', (tester) async {
    await pumpApp(
      tester,
      const Column(
        children: [
          ValueChange(before: 'Rent', after: ''),
          ValueChange(before: '', after: 'Food'),
        ],
      ),
    );
    expectOne(find.text('removed: Rent'));
    expectOne(find.text('added: Food'));
  });

  testWidgets('an entry lists what it changed, Revert lists what comes back, '
      'and a refused revert names the later change', (tester) async {
    final kit = CoreKit();
    await kit.budget(tester, const [TextPart('Rent')]);
    kit.styleTwice();
    kit.write(edit(.insert, at: 5, text: ' due'));
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text(textEdited)).first);
    expectOne(inHistory(find.text('removed: Rent → added: Rent due')));

    await tap(tester, find.text('Revert…'));
    expectOne(find.text('Comes back: Rent'));
    await tap(tester, find.text('Cancel'));

    await tap(tester, inHistory(find.text(textEdited)).at(2));
    await tap(tester, find.text('Revert…'));
    await tap(tester, find.text('Revert'));
    expectOne(find.textContaining('“$textEdited” changed it later'));
    await tap(tester, find.text('Show the later change'));
    expectOne(
      inside(find.byKey(const Key('history detail')), find.text(textEdited)),
    );
    expect(
      kit.core.called('entry_changes').last['actions'],
      kit.core.entries()[1].actions,
    );
  });

  testWidgets('an entry says how many of its changes it leaves out', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.budget(tester, const [TextPart('Rent')]);
    kit.core.answers['entry_changes'] = [
      for (var n = 1; n <= 60; n++)
        BridgeObjectChange(
          kind: 'Row',
          name: 'Row $n',
          after: 'Row $n',
          valuesBefore: const [],
          valuesAfter: const [],
        ),
    ];
    await tap(tester, find.byKey(const Key('sidebar history')));
    final left = inHistory(find.text('and 10 more changes'));
    await tester.scrollUntilVisible(
      left,
      600,
      scrollable: inside(
        find.byKey(const Key('history detail')),
        find.byType(Scrollable),
      ).first,
    );
    expectOne(left);
  });

  testWidgets('a refused revert fills its dialog when the answer arrives and '
      'restores the version its change was made on', (tester) async {
    final kit = await revertDialog(tester, changedLater: true, gated: true);
    await tester.tap(find.text('Revert'));
    await tester.pump();
    expectNone(find.text('Show the later change'));
    kit.core.holds['revert']!.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Show the later change'));
    await tap(tester, find.text('Restore version…'));
    expectNone(find.text('Show the later change'));
    expect(kit.workspace.pageHistory.value, kit.page);
  });

  testWidgets('a refused revert of a cell offers the version of the Page that '
      'shows its Table, one of a Page name offers none', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.core.tables.single.id;
    for (final number in [600.0, 700.0]) {
      kit.change(
        mutation(
          .setCell,
          block: table,
          row: kit.id(expenses.first.id),
          field: kit.id('amount'),
          cell: cell(.number, number: number),
        ),
      );
      kit.later();
    }
    for (final title in ['Budget', 'Costs']) {
      kit.change(mutation(.renamePage, page: kit.page, text: title));
      kit.later();
    }
    final changes = kit.core.entries();
    Future<void> refused(int at) async {
      await tap(tester, inHistory(find.text(changes[at].title)).last);
      await tap(tester, find.text('Revert…'));
      await tap(tester, find.text('Revert'));
      expectOne(find.textContaining('It cannot be reverted cleanly'));
    }

    await tap(tester, find.byKey(const Key('sidebar history')));
    await refused(1);
    expectNone(find.textContaining('Restore version'));
    await tap(tester, find.text('Show the later change'));
    await refused(3);
    await tap(tester, find.text('Restore version…'));
    expect(kit.workspace.pageHistory.value, kit.page);

    final overview = kit.change(
      mutation(.createPage, area: kit.core.areas.first.id, text: 'Overview'),
    );
    kit.change(
      mutation(.addTableView, page: overview.page, block: table, text: ''),
    );
    kit.workspace.pageHistory.value = null;
    kit.workspace.history.value = (
      block: null,
      name: 'Overview',
      page: overview.page,
    );
    await tester.pumpAndSettle();
    await refused(3);
    await tap(tester, find.text('Restore version…'));
    expect(kit.workspace.pageHistory.value, overview.page);
  });

  testWidgets('a field in a change reads as its Table names its kind', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, find.byKey(const Key('sidebar history')));
    for (final kind in BridgeFieldKind.values) {
      final made = kit.change(
        mutation(
          kind == .id ? .addIdField : .addField,
          block: kit.core.tables.single.id,
          last: true,
          text: 'New',
          prefix: kind == .id ? 'EXP' : null,
          fieldKind: kind == .id ? null : kind,
        ),
      );
      final change = await kit.workspace.workspace.entryChanges(
        actions: [made.action],
      );
      expect(change.single.after, 'New (${ShownKind.of(kind).label})');
    }
  });

  testWidgets('a revert dismissed while it loads still completes', (
    tester,
  ) async {
    final kit = await revertDialog(tester, gated: true);
    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open, openLabel, until}) =>
        notices.add(text);
    await tester.tap(find.text('Revert'));
    await tester.pump();
    await key(tester, .escape);
    expectNone(find.text('Revert “Edited text on “Budget””?'));
    kit.core.holds['revert']!.complete();
    await tester.pumpAndSettle();
    expect(kit.reverted, hasLength(1));
    expect(notices, ['Reverted.']);
    expect(
      inHistory(find.text('Reverted: Edited text on “Budget”')),
      findsWidgets,
    );
  });

  testWidgets('a refused revert dismissed while it loads reports its conflict '
      'in the status bar', (tester) async {
    final kit = await revertDialog(tester, changedLater: true, gated: true);
    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open, openLabel, until}) =>
        notices.add(text);
    await tester.tap(find.text('Revert'));
    await tester.pump();
    await key(tester, .escape);
    kit.core.holds['revert']!.complete();
    await tester.pumpAndSettle();
    expect(kit.reverted, hasLength(1));
    expectNone(find.text('Show the later change'));
    expect(notices, [
      'It cannot be reverted cleanly: “$textEdited” changed it later. '
          'History can restore a version of the Page.',
    ]);
  });

  testWidgets(
    'a revert that goes through adds its undo and closes the dialog',
    (tester) async {
      final kit = await revertDialog(tester);
      await tap(tester, find.text('Revert'));
      expect(kit.reverted, hasLength(1));
      expectNone(find.text('Revert “Edited text on “Budget””?'));
    },
  );

  testWidgets('⌘Z undoes your last change and ⇧⌘Z redoes it, also while '
      'typing', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [TextPart('October')]);
    await tap(tester, section(0));
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyZ);
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(.keyZ);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
    expect(kit.core.called('undo'), hasLength(1));
    expect(kit.core.called('redo'), hasLength(1));
    expect(kit.texts, ['October']);
  });

  testWidgets('Restore waits until the chosen version is shown', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.twoVersions(tester);
    await tap(tester, find.byTooltip('Page history'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();

    final loading = kit.core.holds['preview'] = Completer<void>();
    await tester.tap(find.text('Save point'));
    await tester.pump();
    await tester.tap(find.text('Restore version'));
    await tester.pump();
    expect(kit.core.called('restore'), isEmpty);
    loading.complete();

    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expectOne(
      inside(find.byKey(const Key('page history')), sectionText('May')),
    );
    await tester.tap(find.text('Restore version'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(kit.core.called('restore').single['page'], kit.page);
    expect(kit.texts, ['May']);
  });

  testWidgets('a version that cannot be shown says why in place of the one '
      'before, and one no longer chosen says nothing', (tester) async {
    final kit = CoreKit();
    await kit.twoVersions(tester);
    await tap(tester, find.byTooltip('Page history'));
    Future<void> settled() async {
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();
    }

    await settled();
    Finder within(Finder finder) =>
        inside(find.byKey(const Key('page history')), finder);
    final refusal = within(find.textContaining('its content is gone'));

    kit.core.failures['preview'] = 'its content is gone';
    await tester.tap(find.text('Save point'));
    await settled();
    expectOne(refusal);
    expectNone(within(sectionText('October')));
    expectOne(within(find.textContaining('Version from')));
    await tester.tap(find.text('Restore version'));
    await tester.pump();
    expect(kit.core.called('restore'), isEmpty);

    kit.core.failures.remove('preview');
    final versions = find.widgetWithText(ListView, 'Save point');
    final newest = inside(versions, find.byType(InkWell)).first;
    await tester.tap(newest);
    await settled();
    expectNone(refusal);
    expectOne(within(sectionText('October')));

    final late = kit.core.holds['preview'] = Completer<void>();
    await tester.tap(find.text('Save point'));
    await tester.pump();
    expectOne(within(find.textContaining('The current version')));
    kit.core.holds.remove('preview');
    await tester.tap(newest);
    await settled();
    late.completeError('its content is gone');
    await settled();
    expectNone(refusal);
    expectOne(within(sectionText('October')));
  });

  Future<void> askToPurge(WidgetTester tester, Finder menu) async {
    await tap(tester, menu);
    await tap(tester, find.text('Delete earlier versions…'));
    expectOne(find.textContaining('Delete the earlier versions'));
  }

  testWidgets('a deleted Table\'s entry deletes it for good after asking, and '
      'a Table\'s menu deletes its earlier versions', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [TablePart([])]);
    final table = kit.core.tables.single.id;
    final bills = kit
        .change(
          mutation(.createTable, area: kit.core.areas.single.id, text: 'Bills'),
        )
        .block;
    kit.change(mutation(.deleteTable, block: bills));
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text('Deleted the Table “Bills”')).first);
    await tap(tester, find.text('Delete for good…'));
    await tap(tester, find.text('Cancel'));
    expect(kit.purged, isEmpty);
    await tap(tester, find.text('Delete for good…'));
    await tap(tester, find.text('Delete for good'));
    expect(kit.purged.single, (null, bills, null));

    await tap(tester, find.byTooltip('Close'));
    kit.workspace.openTable(table);
    await tester.pumpAndSettle();
    await askToPurge(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Cancel'));
    expect(kit.purged, hasLength(1));
    await askToPurge(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Delete earlier versions'));
    expect(kit.purged.last, (null, table, null));

    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open, openLabel, until}) =>
        notices.add(text);
    kit.core.answers['purge'] = 'disk full';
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
    final kit = CoreKit();
    await kit.twoVersions(tester);
    await tap(tester, find.byTooltip('Page history'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    final menu = find.byKey(const Key('page history actions'));
    await askToPurge(tester, menu);
    await tap(tester, find.text('Cancel'));
    expect(kit.purged, isEmpty);
    await askToPurge(tester, menu);
    await tap(tester, find.text('Delete earlier versions'));
    expect(kit.purged.single, (kit.page, null, null));
  });

  Future<void> open(WidgetTester tester) async {
    await tap(tester, find.byTooltip('Page history'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
  }

  Future<CoreKit> manyVersions(WidgetTester tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [TextPart('May')]);
    for (var day = 0; day < 520; day++) {
      kit
        ..later(const Duration(minutes: 10))
        ..write(edit(.insert, at: 1, text: 'x'));
    }
    return kit;
  }

  testWidgets('the versions of a Page are read on at the end of their list '
      'and all counted before they are deleted', (tester) async {
    final kit = await manyVersions(tester);
    int reads() => kit.core.called('versions').length;
    final list = find.byKey(const Key('page versions'));
    await open(tester);
    expect(reads(), 1);
    await tester.drag(list, const Offset(0, -2000));
    await tester.pumpAndSettle();
    expect(reads(), 1);
    await tester.drag(list, const Offset(0, -20000));
    await tester.pumpAndSettle();
    expect(reads(), 2);
    await tester.tapAt(const Offset(5, 5));
    await tester.pumpAndSettle();

    kit.core.calls.clear();
    await open(tester);
    expect(reads(), 1);
    await askToPurge(tester, find.byKey(const Key('page history actions')));
    expect(reads(), 4);
    expectOne(find.textContaining('Its 521 versions'));
  });

  testWidgets('the count before deleting versions waits for a restore and '
      'includes it', (tester) async {
    final kit = await manyVersions(tester);
    await open(tester);
    await tester.tap(find.text('Save point').first);
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    kit.later(const Duration(minutes: 10));

    final restore = kit.core.holds['restore'] = Completer<void>();
    final versions = kit.core.holds['versions'] = Completer<void>();
    await tester.tap(find.text('Restore version'));
    await tester.pump();
    await tester.tap(find.byKey(const Key('page history actions')));
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.text('Delete earlier versions…'));
    await tester.pump(const Duration(seconds: 1));
    restore.complete();
    await tester.pump(const Duration(seconds: 1));
    expectOne(find.textContaining('Delete the earlier versions'));
    expectNone(find.textContaining('leave this device'));
    versions.complete();
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Its 522 versions'));
  });

  testWidgets('versions are not counted on once the dialog is closed', (
    tester,
  ) async {
    final kit = await manyVersions(tester);
    int reads() => kit.core.called('versions').length;
    await open(tester);
    final versions = kit.core.holds['versions'] = Completer<void>();
    await tester.tap(find.byKey(const Key('page history actions')));
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.text('Delete earlier versions…'));
    await tester.pump(const Duration(seconds: 1));
    expect(reads(), 2);

    await tester.tap(find.text('Cancel'));
    versions.complete();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 20));
    expectNone(find.textContaining('leave this device'));
    await tester.pumpAndSettle();
    expectNone(find.textContaining('Delete the earlier versions'));
    expect(reads(), 2);
  });

  testWidgets('a list of versions that arrives after a newer one is dropped', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.twoVersions(tester);
    final late = kit.core.holds['versions'] = Completer<void>();
    await open(tester);
    kit.core.holds.remove('versions');
    await askToPurge(tester, find.byKey(const Key('page history actions')));
    await tap(tester, find.text('Delete earlier versions'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(kit.core.called('preview'), hasLength(1));

    late.complete();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(kit.core.called('preview'), hasLength(1));
  });

  testWidgets('a closed shell stops following Workspace History', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, const [TextPart('October')]);
    await chord(tester, .metaLeft, .comma);
    expectOne(find.byType(SettingsPage));

    await tester.pumpWidget(const SizedBox());
    kit.workspace.history.value = (block: null, name: '', page: null);
  });
}
