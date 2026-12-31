import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

const _name = BridgeField(
  id: 'name',
  name: 'Name',
  kind: .text,
  options: [],
  formula: '',
);

const _status = BridgeField(
  id: 'status',
  name: 'Status',
  kind: .select,
  options: [
    BridgeOption(id: 'backlog', name: 'Backlog', color: 0),
    BridgeOption(id: 'doing', name: 'In progress', color: 1),
    BridgeOption(id: 'done', name: 'Done', color: 2),
  ],
  formula: '',
);

const _epic = BridgeField(
  id: 'epic',
  name: 'Epic',
  kind: .link,
  link: 'epics',
  options: [],
  formula: '',
);

BridgeField _phase(List<BridgeOption> options) => BridgeField(
  id: 'phase',
  name: 'Phase',
  kind: .select,
  options: options,
  formula: '',
);

BridgeRow _row(String id, String name, [Map<String, BridgeCell>? cells]) =>
    BridgeRow(
      id: id,
      cells: [
        BridgeFieldCell(field: 'name', value: textValue(.text, name)),
        for (final MapEntry(:key, :value) in (cells ?? const {}).entries)
          BridgeFieldCell(field: key, value: value),
      ],
      computed: const [],
    );

BridgeCell _links(List<String> rows) => BridgeCell(
  kind: .links,
  number: 0,
  checked: false,
  files: const [],
  links: [for (final row in rows) BridgeLinkedRow(id: row, name: '')],
);

BridgeRow _ticket(String id, String name, String status, [String? epic]) =>
    _row(id, name, {
      'status': textValue(.select, status),
      if (epic != null) 'epic': _links([epic]),
    });

final _epics = [
  _row('import', 'Import'),
  _row('login', 'Sign-in'),
  _row('next', 'Next'),
];

final _tickets = [
  _ticket('csv', 'CSV breaks', 'doing', 'import'),
  _ticket('sso', 'Single sign-on', 'doing', 'login'),
  _ticket('xlsx', 'Export xlsx', 'backlog', 'import'),
  _ticket('icon', 'Broken icon', 'backlog'),
];

void main() {
  final kit = CoreKit(statusBar: true);

  BridgeView view() =>
      kit.core.viewsOf(kit.page).firstWhere((view) => view.kind == .database);

  Future<void> set(
    WidgetTester tester,
    BridgeTab Function(BridgeTab now) edit,
  ) async {
    kit.retab(edit);
    await tester.pumpAndSettle();
  }

  Future<void> show(
    WidgetTester tester, {
    BridgeLayout layout = .board,
    String group = 'status',
    String? sub = 'epic',
    List<BridgeRow>? rows,
    List<BridgeRow>? epics,
    List<BridgeField> fields = const [_name, _status, _epic],
  }) async {
    await kit.show(tester, [
      TablePart(
        epics ?? _epics,
        name: 'Epics',
        hidden: 'epics',
        fields: const [_name],
      ),
      TablePart(rows ?? _tickets, fields: fields),
    ]);
    if (layout != .table) {
      await set(tester, (tab) => copiedTab(tab, layout: layout));
    }
    await set(tester, (tab) => copiedTab(tab, group: (kit.id(group),)));
    if (sub != null) {
      await set(tester, (tab) => copiedTab(tab, subGroup: (kit.id(sub),)));
    }
  }

  Finder lane(String name) => find.ancestor(
    of: inside(find.byKey(const Key('lane header')), find.text(name)),
    matching: find.byKey(const Key('board lane')),
  );
  Finder cellAt(String name, int column) =>
      inside(lane(name), find.byKey(const Key('board cell'))).at(column);
  Finder head(String name) => around(find.text(name), keyed('column header'));
  Finder card(String name) => around(find.text(name), keyed('board card'));

  Future<void> drag(WidgetTester tester, Finder from, Finder to) async {
    await tester.timedDrag(
      from,
      tester.getCenter(to) - tester.getCenter(from),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
  }

  Future<void> openMenu(WidgetTester tester, String column) =>
      tap(tester, inside(head(column), keyed('board column menu')));

  bool holds(WidgetTester tester, Finder cell, Finder card) =>
      tester.getRect(cell).contains(tester.getCenter(card));

  BridgeRow stored(String ticket) => kit.core
      .now(
        (bridge) =>
            bridge.query(query: query(.rows, block: view().block, limit: 50)),
      )
      .rows
      .firstWhere((row) => row.id == kit.id(ticket));

  List<String> valuesOf(String ticket, String field) => [
    for (final cell in stored(ticket).cells)
      if (cell.field == kit.id(field)) ...heldValues(cell.value),
  ];

  testWidgets('a Sub-group splits the columns by the rows a field links to, '
      'and one folds', (tester) async {
    await show(tester);
    expect(
      tester.getTopLeft(lane('Import')).dy,
      lessThan(tester.getTopLeft(lane('Sign-in')).dy),
    );
    expect(
      tester.getTopLeft(lane('Sign-in')).dy,
      lessThan(tester.getTopLeft(lane('No Epic')).dy),
    );
    expect(holds(tester, cellAt('Import', 0), card('Export xlsx')), isTrue);
    expect(holds(tester, cellAt('Import', 1), card('CSV breaks')), isTrue);
    expect(holds(tester, cellAt('Sign-in', 1), card('Single sign-on')), isTrue);
    expectOne(inside(head('In progress'), find.text('2')));
    await tap(tester, find.text('Import'));
    expectTexts(['Single sign-on'], none: ['CSV breaks']);
    expect(
      view().tabs.first.subFolded.single.links.single.id,
      kit.id('import'),
    );
    await tap(tester, find.text('Import'));
    expectOne(find.text('CSV breaks'));
    await drag(tester, card('CSV breaks'), cellAt('Sign-in', 2));
    await undo(tester);
    expect(valuesOf('csv', 'status'), [kit.id('doing')]);
    expect(valuesOf('csv', 'epic'), [kit.id('import')]);
  });

  testWidgets('a new card takes the column and the Sub-group it is added in', (
    tester,
  ) async {
    await show(tester);
    final empty = tester.getRect(cellAt('Sign-in', 2));
    final add = find
        .text('New')
        .evaluate()
        .map((found) => find.byElementPredicate((each) => each == found))
        .firstWhere((found) => empty.contains(tester.getCenter(found)));
    await tap(tester, add);
    final added = kit.core
        .now(
          (bridge) =>
              bridge.query(query: query(.rows, block: view().block, limit: 50)),
        )
        .rows
        .last;
    expect([
      for (final cell in added.cells) ...heldValues(cell.value),
    ], unorderedEquals([kit.id('done'), kit.id('login')]));
  });

  Future<void> toggleEmptyGroups(WidgetTester tester) async {
    await tap(tester, find.byKey(const Key('table group')));
    await tap(tester, find.byKey(const Key('show empty groups')));
    await tester.tapAt(const Offset(1390, 890));
    await tester.pumpAndSettle();
  }

  final groupLines = find.byKey(const Key('group header'));

  testWidgets('a Table shows a linked row nothing links to yet, and a row '
      'dropped on it links to it', (tester) async {
    await show(tester, layout: .table, group: 'epic', sub: null);
    expectNone(inside(groupLines, find.text('Next')));
    await toggleEmptyGroups(tester);
    expect(view().tabs.first.emptyGroups, [
      BridgeEmptyGroups(field: kit.id('epic'), shown: true),
    ]);
    expectOne(inside(groupLines, find.text('Next')));
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: const Offset(1300, 850));
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(find.text('Broken icon')));
    await tester.pumpAndSettle();
    await drag(
      tester,
      find.byKey(const Key('row menu button')),
      inside(groupLines, find.text('Next')),
    );
    expect(valuesOf('icon', 'epic'), [kit.id('next')]);
    await toggleEmptyGroups(tester);
    expectOne(inside(groupLines, find.text('Next')));
  });

  Finder hide(String group) => inside(
    find.ancestor(of: find.text(group), matching: groupLines),
    find.byKey(const Key('hide group')),
  );
  final undoButton = find.byKey(const Key('status undo'));

  testWidgets('a Board whose Group field is deleted shows the columns of the '
      'next field as that field has them', (tester) async {
    await show(
      tester,
      sub: null,
      fields: [
        _name,
        _status,
        _epic,
        _phase([const BridgeOption(id: 'plan', name: 'Plan', color: 0)]),
      ],
      group: 'phase',
    );
    await toggleEmptyGroups(tester);
    expectNone(head('Plan'));
    await kit.workspace.apply(
      mutation(.removeField, block: view().block, field: kit.id('phase')),
    );
    await tester.pumpAndSettle();
    expectOne(head('Backlog'));
    expectOne(head('Done'));
  });

  testWidgets('a card dropped on a hidden column moves there and says so, '
      'and Undo brings it back', (tester) async {
    await show(tester);
    await openMenu(tester, 'Done');
    await tap(tester, find.text('Hide column'));
    await drag(tester, card('Broken icon'), find.byTooltip('Show column'));
    expect(valuesOf('icon', 'status'), [kit.id('done')]);
    expect(valuesOf('icon', 'epic'), isEmpty);
    expectNone(card('Broken icon'));
    expectOne(find.text('Moved to Done'));
    await tap(tester, undoButton);
    expect(valuesOf('icon', 'status'), [kit.id('backlog')]);
    expectOne(card('Broken icon'));
  });

  testWidgets('a screen reader finds Hide group without a pointer and hears '
      'whether empty groups show', (tester) async {
    final semantics = tester.ensureSemantics();
    await show(tester, layout: .table, sub: null);
    expect(
      tester.getSemantics(hide('Backlog')),
      isSemantics(label: 'Hide group', isButton: true, hasTapAction: true),
    );
    await tap(tester, find.byKey(const Key('table group')));
    Matcher shows({required bool on}) =>
        isSemantics(hasToggledState: true, isToggled: on);
    final entry = find.byKey(const Key('show empty groups'));
    expect(tester.getSemantics(entry), shows(on: true));
    await tap(tester, entry);
    expect(tester.getSemantics(entry), shows(on: false));
    semantics.dispose();
  });

  testWidgets('a card dropped on no linked row loses its link', (tester) async {
    await show(tester, group: 'epic', sub: null);
    await drag(tester, card('Single sign-on'), card('Broken icon'));
    expect(valuesOf('sso', 'epic'), isEmpty);
  });

  testWidgets('a row dropped on a Table Sub-group takes its value', (
    tester,
  ) async {
    await show(tester, layout: .table);
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: const Offset(1300, 850));
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(find.text('Broken icon')));
    await tester.pumpAndSettle();
    await drag(
      tester,
      find.byKey(const Key('row menu button')),
      find.byKey(const Key('sub-group header')).last,
    );
    expect(valuesOf('icon', 'epic'), [kit.id('login')]);

    final filled = BridgeFieldTotal(field: kit.id('status'), total: .filled);
    await set(tester, (tab) => copiedTab(tab, totals: [filled]));
    await kit.workspace.apply(
      mutation(
        .setCell,
        block: kit.id('epics'),
        row: kit.id('login'),
        field: kit.id('name'),
        cell: textValue(.text, 'Single sign-in'),
      ),
    );
    await tester.pumpAndSettle();
    final subs = find.byKey(const Key('sub-group header'));
    expect(inside(subs, find.text('Single sign-in')), findsWidgets);
  });
}
