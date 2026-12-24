import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/table_groups.dart';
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

const _points = BridgeField(
  id: 'points',
  name: 'Points',
  kind: .number,
  options: [],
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

final _sized = [
  _row('csv', 'CSV breaks', {
    'status': textValue(.select, 'doing'),
    'epic': _links(['import']),
    'points': numberValue(5),
  }),
  _row('sso', 'Single sign-on', {
    'status': textValue(.select, 'doing'),
    'epic': _links(['login']),
    'points': numberValue(3),
  }),
];

final _tickets = [
  _ticket('csv', 'CSV breaks', 'doing', 'import'),
  _ticket('sso', 'Single sign-on', 'doing', 'login'),
  _ticket('xlsx', 'Export xlsx', 'backlog', 'import'),
  _ticket('icon', 'Broken icon', 'backlog'),
];

BridgeGroup _group(BridgeCell value, int count) => BridgeGroup(
  value: value,
  count: count,
  again: 0,
  spread: 0,
  rows: const [],
  totals: const [],
);

void main() {
  final kit = CoreKit(statusBar: true);

  BridgeView view() =>
      kit.core.viewsOf(kit.page).firstWhere((view) => view.kind == .database);

  Future<void> set(
    WidgetTester tester,
    BridgeMutationKind kind, {
    String? field,
    BridgeLayout layout = .table,
    List<BridgeSort> sorts = const [],
  }) async {
    await kit.workspace.apply(
      mutation(
        kind,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        field: field,
        layout: layout,
        sorts: sorts,
      ),
    );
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
    if (layout != .table) await set(tester, .setTabLayout, layout: layout);
    await set(tester, .setTabGroup, field: kit.id(group));
    if (sub != null) await set(tester, .setTabSubGroup, field: kit.id(sub));
  }

  Finder lane(String name) => find.ancestor(
    of: inside(find.byKey(const Key('lane header')), find.text(name)),
    matching: find.byKey(const Key('board lane')),
  );
  Finder cellAt(String name, int column) =>
      inside(lane(name), find.byKey(const Key('board cell'))).at(column);
  Finder head(String name) => find.ancestor(
    of: find.text(name),
    matching: find.byKey(const Key('column header')),
  );
  Finder card(String name) => find.ancestor(
    of: find.text(name),
    matching: find.byKey(const Key('board card')),
  );

  Future<void> drag(WidgetTester tester, Finder from, Finder to) async {
    await tester.timedDrag(
      from,
      tester.getCenter(to) - tester.getCenter(from),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
  }

  Future<void> openMenu(WidgetTester tester, String column) => tap(
    tester,
    inside(head(column), find.byKey(const Key('board column menu'))),
  );

  Future<void> limit(WidgetTester tester, String column, String rows) async {
    await openMenu(tester, column);
    await typeInto(tester, find.byKey(const Key('column limit')), rows);
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
  }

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
    expectNone(find.text('CSV breaks'));
    expectOne(find.text('Single sign-on'));
    expect(
      view().tabs.first.subFolded.single.links.single.id,
      kit.id('import'),
    );
    await tap(tester, find.text('Import'));
    expectOne(find.text('CSV breaks'));
  });

  testWidgets('a drop in another Sub-group and column changes both fields in '
      'one step', (tester) async {
    await show(tester);
    await drag(tester, card('CSV breaks'), cellAt('Sign-in', 2));
    expect(valuesOf('csv', 'status'), [kit.id('done')]);
    expect(valuesOf('csv', 'epic'), [kit.id('login')]);
    expect(holds(tester, cellAt('Sign-in', 2), card('CSV breaks')), isTrue);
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

  testWidgets('a limit stands beside the count, warns when it is passed and '
      'never refuses a card', (tester) async {
    await show(tester, sub: null);
    await limit(tester, 'In progress', '2');
    expectOne(inside(head('In progress'), find.text('2 / 2')));
    expectNone(find.byTooltip('Over the limit'));

    final gesture = await tester.startGesture(
      tester.getCenter(card('Broken icon')),
    );
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.moveBy(const Offset(20, 0));
    await gesture.moveTo(tester.getCenter(card('CSV breaks')));
    await tester.pump();
    expectOne(inside(head('In progress'), find.text('3 / 2')));
    await gesture.up();
    await tester.pumpAndSettle();
    expect(valuesOf('icon', 'status'), [kit.id('doing')]);
    expectOne(inside(head('In progress'), find.text('3 / 2')));
    expectOne(find.byTooltip('Over the limit'));

    await tap(tester, find.byKey(const Key('table search')));
    await typeInto(tester, find.byKey(const Key('table search field')), 'CSV');
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    expectNone(find.text('Broken icon'));
    expectOne(inside(head('In progress'), find.text('3 / 2')));

    await limit(tester, 'In progress', '');
    expect(view().tabs.first.limits, isEmpty);
    expectNone(find.byTooltip('Over the limit'));
  });

  testWidgets('a column is renamed in place, hidden and shown again', (
    tester,
  ) async {
    await show(tester);
    await openMenu(tester, 'In progress');
    await tap(tester, find.text('Rename'));
    await typeInto(tester, find.byKey(const Key('column name')), 'Doing');
    await key(tester, .enter);
    expectOne(head('Doing'));
    await openMenu(tester, 'Doing');
    await tap(tester, find.text('Hide column'));
    expectNone(head('Doing'));
    expectNone(find.text('CSV breaks'));
    expect(holds(tester, cellAt('Import', 0), card('Export xlsx')), isTrue);
    await tap(tester, find.byTooltip('Show column'));
    expectOne(head('Doing'));
    expectOne(find.text('CSV breaks'));
  });

  testWidgets('a Board without a chosen Group hides a column too', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(_tickets.sublist(3), fields: const [_name, _status]),
    ]);
    await set(tester, .setTabLayout, layout: .board);
    expect(view().tabs.first.group, isNull);
    await openMenu(tester, 'Backlog');
    await tap(tester, find.text('Hide column'));
    expectNone(find.text('Broken icon'));
  });

  testWidgets('a Board groups by the rows a field links to, and a card goes '
      'back to none', (tester) async {
    await show(tester, group: 'epic', sub: null);
    expectOne(head('Import'));
    await drag(tester, card('Single sign-on'), card('Broken icon'));
    expect(valuesOf('sso', 'epic'), isEmpty);
    await drag(tester, card('Broken icon'), card('CSV breaks'));
    expect(valuesOf('icon', 'epic'), [kit.id('import')]);
  });

  testWidgets('a Table nests the Sub-group in each group, and a row dropped '
      'on one takes both values', (tester) async {
    await show(tester, layout: .table);
    final heads = find.byKey(const Key('group header'));
    final subs = find.byKey(const Key('sub-group header'));
    expectOne(inside(heads, find.text('Backlog')));
    expectOne(inside(heads, find.text('In progress')));
    expect(subs, findsNWidgets(4));
    final grip = find.byKey(const Key('row menu button'));
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: const Offset(1300, 850));
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(find.text('Broken icon')));
    await tester.pumpAndSettle();
    await drag(tester, grip, subs.last);
    expect(valuesOf('icon', 'status'), [kit.id('doing')]);
    expect(valuesOf('icon', 'epic'), [kit.id('login')]);

    await tap(tester, inside(subs.last, find.byKey(const Key('fold group'))));
    expectNone(find.text('Single sign-on'));
    expectOne(find.text('CSV breaks'));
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

  testWidgets('a Board shows a linked row without cards as an empty column, '
      'and hides an unused option when told to', (tester) async {
    await show(tester, group: 'epic', sub: null);
    expectNone(head('Next'));
    await toggleEmptyGroups(tester);
    expectOne(head('Next'));
    await set(tester, .setTabGroup, field: kit.id('status'));
    expectOne(head('Done'));
    await toggleEmptyGroups(tester);
    expectNone(head('Done'));
    expectOne(head('Backlog'));
  });

  testWidgets('a Table hides a group, lists it at its foot and shows it '
      'again, also as a Board', (tester) async {
    await show(tester, layout: .table, sub: null);
    final line = find.ancestor(
      of: find.text('In progress'),
      matching: groupLines,
    );
    await tap(tester, inside(line, find.byKey(const Key('hide group'))));
    expectNone(line);
    expectNone(find.text('CSV breaks'));
    expectOne(find.text('Export xlsx'));
    expectOne(find.text('4 rows'));
    final foot = find.byKey(const Key('hidden groups'));
    expectOne(inside(foot, find.text('In progress')));

    await set(tester, .setTabLayout, layout: .board);
    expectNone(head('In progress'));
    await tap(tester, find.byTooltip('Show column'));
    expectOne(head('In progress'));

    await set(tester, .setTabLayout);
    expectOne(line);
    expectNone(foot);
  });

  Finder hide(String group) => inside(
    find.ancestor(of: find.text(group), matching: groupLines),
    find.byKey(const Key('hide group')),
  );
  final undoButton = find.byKey(const Key('status undo'));

  Future<void> grab(WidgetTester tester, String row) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: const Offset(1300, 850));
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(find.text(row)));
    await tester.pumpAndSettle();
  }

  Future<void> search(WidgetTester tester, String text) async {
    final field = find.byKey(const Key('table search field'));
    if (field.evaluate().isEmpty) {
      await tap(tester, find.byKey(const Key('table search')));
    }
    await typeInto(tester, field, text);
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
  }

  testWidgets('a search leaves out the linked rows without a hit, and keeps '
      'the columns of a Select field', (tester) async {
    await show(tester, layout: .table, group: 'epic', sub: null);
    await toggleEmptyGroups(tester);
    expectOne(inside(groupLines, find.text('Next')));
    await search(tester, 'CSV');
    expect(groupLines, findsOneWidget);
    await set(tester, .setTabLayout, layout: .board);
    expectOne(head('Import'));
    expectNone(head('Next'));
    await set(tester, .setTabGroup, field: kit.id('status'));
    expectOne(head('Done'));
    await set(tester, .setTabGroup, field: kit.id('epic'));
    await search(tester, '');
    expectOne(head('Next'));
  });

  testWidgets('a search on a Board draws the column of a hit after more than '
      'fifty columns', (tester) async {
    final options = [
      for (var at = 0; at < 60; at++)
        BridgeOption(id: 'o$at', name: 'Option $at', color: 0),
    ];
    await show(
      tester,
      sub: null,
      fields: [_name, _status, _epic, _phase(options)],
      group: 'phase',
      rows: [
        _row('first', 'First card', {'phase': textValue(.select, 'o0')}),
        _row('late', 'Late card', {'phase': textValue(.select, 'o55')}),
      ],
    );
    expectNone(card('Late card'));
    expectOne(find.byKey(const Key('more columns')));
    await search(tester, 'Late');
    expectOne(card('Late card'));
    expectOne(head('Option 55'));
    expectOne(head('Option 0'));
    expectNone(head('Option 54'));
    expectNone(find.byKey(const Key('more columns')));
  });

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

  testWidgets('a Sub-group of a Table with a total takes the new name of its '
      'linked row', (tester) async {
    await show(tester, layout: .table);
    await kit.workspace.apply(
      mutation(
        .setTabTotal,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        field: kit.id('status'),
        total: .filled,
      ),
    );
    await tester.pumpAndSettle();
    final subs = find.byKey(const Key('sub-group header'));
    expect(inside(subs, find.text('Sign-in')), findsWidgets);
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
    expectNone(inside(subs, find.text('Sign-in')));
    expect(inside(subs, find.text('Single sign-in')), findsWidgets);
  });

  testWidgets('groups hidden one right after the other all stay hidden, and '
      'the foot still counts the rows', (tester) async {
    await show(tester, layout: .table, sub: null);
    final groups = [
      ('backlog', 'Backlog'),
      ('doing', 'In progress'),
      ('done', 'Done'),
    ]..sort((a, b) => kit.id(b.$1).compareTo(kit.id(a.$1)));
    final buttons = [
      for (final (_, name) in groups) tester.getCenter(hide(name)),
    ];
    for (final button in buttons) {
      await tester.tapAt(button);
    }
    await tester.pumpAndSettle();
    expect(view().tabs.first.hidden, hasLength(3));
    expectNone(groupLines);
    expectOne(find.text('4 rows'));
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

  testWidgets('a row dropped on a hidden group of a Table moves there too', (
    tester,
  ) async {
    await show(tester, layout: .table, group: 'epic', sub: null);
    await tap(tester, hide('Sign-in'));
    await grab(tester, 'CSV breaks');
    await drag(
      tester,
      find.byKey(const Key('row menu button')),
      find.byTooltip('Show group'),
    );
    expect(valuesOf('csv', 'epic'), [kit.id('login')]);
    expectOne(find.text('Moved to Sign-in'));
    await tap(tester, undoButton);
    expect(valuesOf('csv', 'epic'), [kit.id('import')]);
  });

  testWidgets('a card held over the columns left out draws the next ones', (
    tester,
  ) async {
    await show(
      tester,
      group: 'epic',
      sub: null,
      epics: [
        ..._epics,
        for (var epic = 0; epic < 60; epic++) _row('e$epic', 'Epic $epic'),
      ],
    );
    await toggleEmptyGroups(tester);
    expectNone(head('Epic 59'));
    final columns = find.byKey(const Key('board columns'));
    final across = tester
        .widget<SingleChildScrollView>(columns)
        .controller!
        .position;
    final held = await tester.startGesture(
      tester.getCenter(card('Broken icon')),
    );
    await held.moveBy(const Offset(30, 0));
    await tester.pump();
    across.jumpTo(across.maxScrollExtent);
    await tester.pump();
    final more = find.byKey(const Key('more columns'));
    await held.moveTo(tester.getCenter(more));
    await tester.pump(const Duration(milliseconds: 300));
    expectOne(more);
    await tester.pump(const Duration(milliseconds: 400));
    await tester.pump();
    expectNone(more);
    expectOne(head('Epic 59'));
    across.jumpTo(across.maxScrollExtent);
    await tester.pump();
    await held.moveTo(tester.getCenter(find.text('Epic 59')));
    await tester.pump();
    await held.up();
    await tester.pumpAndSettle();
    expect(valuesOf('icon', 'epic'), [kit.id('e59')]);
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

  testWidgets('every column of a Board adds up a field, with and without '
      'Sub-groups', (tester) async {
    await show(
      tester,
      sub: null,
      rows: _sized,
      fields: const [_name, _status, _epic, _points],
    );
    Finder total(String column, String text) =>
        inside(head(column), find.textContaining(text, findRichText: true));

    await openMenu(tester, 'In progress');
    await tap(tester, find.text('Calculate'));
    await tap(
      tester,
      inside(
        find.byKey(const Key('table query menu')),
        find.text('Points'),
      ).last,
    );
    await tap(
      tester,
      inside(find.byKey(const Key('total menu')), find.text('Sum')),
    );
    expect(view().tabs.first.totals.single.total, BridgeTotal.sum);
    expectOne(total('In progress', 'Points 8'));
    expectOne(total('Backlog', 'Points –'));

    await set(tester, .setTabSubGroup, field: kit.id('epic'));
    expectOne(total('In progress', 'Points 8'));

    await set(tester, .setTabLayout);
    expect(find.textContaining('Sum 8', findRichText: true), findsWidgets);
  });

  test('the lines of nested groups know their rows both ways', () {
    final lanes = ['a', 'b'].map((name) => textValue(.text, name)).toList();
    final lines = GroupLines(
      [_group(checkedValue(false), 3), _group(checkedValue(true), 2)],
      (_) => false,
      subtotals: true,
      subs: [
        BridgeSubGroup(
          group: _group(lanes[0], 3),
          cells: const [
            BridgeSubCell(at: 0, count: 2, rows: []),
            BridgeSubCell(at: 1, count: 1, rows: []),
          ],
        ),
        BridgeSubGroup(
          group: _group(lanes[1], 2),
          cells: const [
            BridgeSubCell(at: 0, count: 1, rows: []),
            BridgeSubCell(at: 1, count: 1, rows: []),
          ],
        ),
      ],
      subFolded: (value) => value == lanes[1],
    );
    expect((lines.rowCount, lines.lineCount, lines.total), (3, 11, 5));
    expect(
      [for (var row = 0; row < 3; row++) lines.at(lines.lineOf(row)).row],
      [0, 1, 2],
    );
    expect(lines.groupOf(2)?.group.value.checked, isTrue);
    expect(lines.at(4).head?.sub?.group.value, lanes[1]);
    expect(lines.at(4).head?.count, 1);
    expect(lines.at(5).subtotal, 0);
    expect(
      [for (final part in lines.within(1, 9)) (part.start, part.count)],
      [(1, 1), (0, 1)],
    );
  });
}
