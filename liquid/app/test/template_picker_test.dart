import 'package:flutter/gestures.dart';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/templates.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/command_center.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

BridgeField _field(String id, String name, [FieldKind kind = .text]) =>
    BridgeField(
      id: id,
      name: name,
      kind: kind,
      options: const [],
      formula: '',
      several: kind == .link,
    );

TablePart _table(
  String name, {
  int rows = 0,
  String? hidden,
  List<BridgeField> more = const [],
}) => TablePart(
  name: name,
  hidden: hidden,
  fields: [_field('$name name', 'Name'), ...more],
  [
    for (var at = 0; at < rows; at++)
      BridgeRow(
        id: '$name $at',
        cells: [
          BridgeFieldCell(
            field: '$name name',
            value: cell(.text, text: '$name $at'),
          ),
        ],
        computed: const [],
      ),
  ],
);

void main() {
  final kit = CoreKit(statusBar: true);

  Finder inSidebar(String text) =>
      inside(find.byType(Sidebar), find.text(text));

  Future<void> rowMenu(WidgetTester tester, String row, String action) async {
    await tester.tapAt(
      tester.getCenter(inSidebar(row).first),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text(action).last);
  }

  String area() => kit.core.areas.first.id;

  String shipped(String title) => kit.core
      .now((bridge) => bridge.templates())
      .singleWhere((entry) => entry.area == null && entry.title == title)
      .id;

  String named(String title, {bool template = false}) => kit.core
      .pagesOf(area())
      .singleWhere((page) => page.title == title && page.template == template)
      .id;

  void addPage(String title, {String? parent, String? showing}) {
    final page = kit
        .change(
          mutation(.createPage, area: area(), parent: parent, text: title),
        )
        .page;
    if (showing != null) {
      kit.change(mutation(.addTableView, page: page, block: showing, text: ''));
    }
  }

  void automate(String name, String on, {String? adds, String? makes}) =>
      kit.change(
        mutation(
          .createAutomation,
          automationSetup: BridgeAutomationSetup(
            name: name,
            trigger: BridgeTrigger(kind: .rowAdded, table: on),
            conditions: const [],
            steps: [
              if (makes != null)
                BridgeStep(
                  kind: .createPage,
                  template: makes,
                  area: area(),
                  row: true,
                  cells: const [],
                )
              else if (adds == null)
                const BridgeStep(kind: .notify, cells: [], message: 'New')
              else
                BridgeStep(kind: .addRow, table: adds, cells: const []),
            ],
          ),
        ),
      );

  Future<void> show(
    WidgetTester tester, {
    String title = 'Wins',
    List<Part> parts = const [TextPart('Wins')],
  }) async {
    await kit.show(tester, parts);
    kit.change(mutation(.renamePage, page: kit.page, text: title));
    await tester.pumpAndSettle();
  }

  Future<void> pick(WidgetTester tester) async {
    await areaMenu(tester);
    await tap(tester, find.byKey(const Key('from template')));
  }

  List<String> pages() => [
    for (final page in kit.core.pagesOf(area())) page.title,
  ];

  testWidgets('a click on a template makes its Page, and Undo takes only that '
      'back', (tester) async {
    await show(tester);
    await tap(tester, inSidebar('Ticket board'));
    expectNone(find.byKey(const Key('template picker')));
    final made = kit.applied(.createPageFrom).single;
    expect((made.area, made.template), (area(), shipped('Ticket board')));
    expect(kit.workspace.open.value?.page, named('Ticket board'));
    expectOne(find.text('Made “Ticket board” with 2 Tables and 1 Automation'));
    await kit.workspace.rename(kit.page, 'Written meanwhile');
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('status undo')));
    expect(pages(), ['Written meanwhile']);
    expect(kit.core.tables, isEmpty);
  });

  testWidgets('a template that brings nothing can be taken back too', (
    tester,
  ) async {
    await show(tester);
    await kit.workspace.templates.save(kit.page);
    await tester.pumpAndSettle();
    final own = named('Wins', template: true);
    await pick(tester);
    await tap(tester, find.byKey(ValueKey('pick $own')));
    expectNone(find.byKey(const Key('template picker')));
    expectOne(find.text('Made “Wins”'));
    expect(pages(), hasLength(3));
    await tap(tester, find.byKey(const Key('status undo')));
    expect(pages(), hasLength(2));
  });

  testWidgets('a double click on a template makes one Page, also where the '
      'rows move up under it', (tester) async {
    await show(tester);
    await tap(tester, inSidebar('Ticket board'));
    for (final folded in [false, true]) {
      if (folded) await tap(tester, find.byKey(const Key('fold Tables')));
      for (final gap in [0, 120, 250]) {
        await tester.pump(kDoubleTapTimeout);
        final before = kit.applied(.createPageFrom).length;
        final at = tester.getCenter(inSidebar('CRM').last);
        await tester.tapAt(at);
        if (gap > 0) await tester.pump(Duration(milliseconds: gap));
        await tester.tapAt(at);
        await tester.pumpAndSettle();
        final made = kit.applied(.createPageFrom).skip(before);
        expect(made.map((change) => change.template), [shipped('CRM')]);
        final open = kit.workspace.open.value!.page;
        expect(kit.workspace.titleOf(open), 'CRM', reason: '$folded $gap');
      }
    }
  });

  testWidgets('a double click on New Page from template in the menu makes one '
      'Page', (tester) async {
    await show(tester);
    final row = inSidebar('CRM');
    await tester.tapAt(tester.getCenter(row), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    final at = tester.getCenter(find.text('New Page from template').last);
    await tester.tapAt(at);
    await tester.pump(const Duration(milliseconds: 120));
    await tester.tapAt(at);
    await tester.pumpAndSettle();
    expect(kit.applied(.createPageFrom), hasLength(1));
  });

  testWidgets('Enter held or pressed twice on a template makes one Page, and '
      'pressed again later another', (tester) async {
    await show(tester);
    await tabTo(tester, find.byKey(ValueKey('template ${shipped('CRM')}')));
    await tester.sendKeyDownEvent(.enter);
    for (final wait in [500, 40, 40, 40]) {
      await tester.pump(Duration(milliseconds: wait));
      await tester.sendKeyRepeatEvent(.enter);
    }
    await tester.sendKeyUpEvent(.enter);
    await tester.pumpAndSettle();
    expect(kit.applied(.createPageFrom), hasLength(1));
    await tester.pump(kDoubleTapTimeout);
    await tester.sendKeyEvent(.enter);
    await tester.pump(const Duration(milliseconds: 100));
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(kit.applied(.createPageFrom), hasLength(2));
  });

  testWidgets('Save as template is offered for a Page and not for a template', (
    tester,
  ) async {
    await show(tester);
    Future<Finder> offered() async {
      await chord(tester, .metaLeft, .keyK);
      await tester.enterText(find.byType(TextField).last, '>Save as template');
      await tester.pumpAndSettle();
      return inside(
        find.byType(CommandCenter),
        find.text('Save as template', findRichText: true),
      );
    }

    expect(await offered(), findsWidgets);
    await key(tester, .escape);
    await kit.workspace.templates.save(kit.page);
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value?.page, isNot(kit.page));
    expect(await offered(), findsNothing);
  });

  testWidgets('the picker is searched and used by keyboard alone', (
    tester,
  ) async {
    await show(tester);
    await pick(tester);
    final search = find.byKey(const Key('template search'));
    await typeInto(tester, search, 'nothing like it');
    expectOne(find.text('No template found'));
    await typeInto(tester, search, '');
    await key(tester, .arrowDown);
    await key(tester, .arrowDown);
    await key(tester, .arrowUp);
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    final made = kit.applied(.createPageFrom).single;
    expect(made.template, shipped('CRM'));
  });

  testWidgets('a deleted template from Liquid leaves the lists and can be '
      'brought back', (tester) async {
    await show(tester);
    final board = shipped('Ticket board');
    await rowMenu(tester, 'Ticket board', 'Delete template');
    expectNone(inSidebar('Ticket board'));
    expectOne(find.text('Deleted the template “Ticket board”'));
    await chord(tester, .metaLeft, .keyK);
    await tester.enterText(find.byType(TextField).last, '>New Page from');
    await tester.pumpAndSettle();
    expectNone(
      find.textContaining('New Page from “Ticket board”', findRichText: true),
    );
    await key(tester, .escape);
    await pick(tester);
    await tap(tester, find.byKey(const Key('show removed')));
    await tap(tester, find.byKey(ValueKey('pick $board')));
    expect(kit.applied(.setTemplateRemoved).map((change) => change.on_), [
      true,
      false,
    ]);
    expectOne(find.byKey(ValueKey('edit $board')));
    expect(kit.applied(.createPageFrom), isEmpty);
  });

  testWidgets('Edit template turns one from Liquid into your own and opens '
      'it', (tester) async {
    await show(tester);
    final board = shipped('Ticket board');
    await pick(tester);
    await tap(tester, find.byKey(ValueKey('edit $board')));
    final edited = kit.applied(.editTemplate).single;
    expect((edited.template, edited.area), (board, area()));
    expect(kit.workspace.open.value?.page, edited.id);
    expectOne(find.byKey(const Key('template line')));
    expectOne(inSidebar('Ticket board'));
  });

  testWidgets('saving decides per Table and says it in one sentence', (
    tester,
  ) async {
    await show(
      tester,
      title: 'Triage',
      parts: [
        _table('Epics', rows: 1, hidden: 'epics'),
        _table('Tickets', rows: 3, more: [_field('epic', 'Epic', .link)]),
        _table('Customers', rows: 9),
      ],
    );
    final [tickets, customers] = [for (final view in kit.views) view.block];
    kit.change(
      mutation(
        .setFieldLink,
        block: tickets,
        field: kit.id('epic'),
        link: kit.id('epics'),
      ),
    );
    for (final title in ['How we triage', 'Release checklist']) {
      addPage(title, parent: kit.page);
    }
    addPage('Sales', showing: customers);
    automate('Assign a ticket', tickets);
    automate('Tell the customer', tickets, adds: customers);
    await tester.pumpAndSettle();
    await rowMenu(tester, 'Triage', 'Save as template');
    final template = named('Triage', template: true);
    expect(kit.workspace.open.value?.page, template);
    expectOne(
      find.text(
        'Saved “Triage” as a template with the 2 Pages inside: each new Page '
        'gets its own “Tickets” and “Epics” without the rows and uses the '
        'same “Customers”; 1 Automation comes along, switched off',
      ),
    );
    expectOne(
      find.text(
        'This is a template. Pages made from it use the same Table: '
        'Customers.',
      ),
    );
    await kit.workspace.rename(named('Sales'), 'Sales 2027');
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('status undo')));
    expect(pages(), [
      'Triage',
      'How we triage',
      'Release checklist',
      'Sales 2027',
    ]);
    expect(kit.core.tables, hasLength(3));
  });

  testWidgets('a template of an Automation comes along and is found only in '
      'its template', (tester) async {
    await show(tester, title: 'Board', parts: [_table('Tickets')]);
    final tickets = kit.blockAt(0);
    addPage('Report', showing: tickets);
    await tester.pumpAndSettle();
    await kit.workspace.templates.save(named('Report'));
    kit.change(mutation(.deletePage, page: named('Report')));
    final report = named('Report', template: true);
    automate('Begin the report', tickets, makes: report);
    await tester.pumpAndSettle();
    await rowMenu(tester, 'Board', 'Save as template');
    expectOne(
      find.textContaining(
        '“Tickets” without the rows; 1 template and 1 Automation come along, '
        'Automations switched off',
      ),
    );
    final template = named('Board', template: true);
    final own = kit.core
        .pagesOf(area())
        .singleWhere((page) => page.parent == template);
    final templates = kit.workspace.templates;
    List<String> ids(List<BridgeTemplateEntry> entries) => [
      for (final entry in entries) entry.id,
    ];
    expect((own.title, own.template), ('Report', true));
    expect(ids(templates.listed), isNot(contains(own.id)));
    expect(ids(templates.usableIn(template)), contains(own.id));
    final copy = kit.core.viewsOf(template).single.block;
    final offered = templates.offered(kit.workspace.tables.value, page: own.id);
    expect(offered.map((table) => table.id), contains(copy));

    await tap(tester, inSidebar('Report').first);
    expectOne(
      find.text('This template belongs to “Board” and comes along with it.'),
    );
    expectNone(find.byKey(const Key('use template')));

    await pick(tester);
    await tap(tester, find.byKey(ValueKey('pick $template')));
    expectOne(
      find.text('Made “Board” with 1 Table, 1 template, and 1 Automation'),
    );
    expect(templates.own.map((entry) => entry.title), [
      'Board',
      'Report',
      'Report 2',
    ]);
  });

  testWidgets('what belongs to a template is found only in it', (tester) async {
    await show(tester, parts: [_table('Tickets')]);
    automate('Assign a ticket', kit.blockAt(0));
    await kit.workspace.templates.save(kit.page);
    final template = kit.workspace.open.value!.page;
    final own = kit.core.viewsOf(template).single.block;
    kit.change(mutation(.renameDatabase, block: own, text: 'Of the template'));
    await tester.pumpAndSettle();
    final table = kit.core.tables.singleWhere((known) => known.id == own);
    final kept = kit.core
        .ask(.automations)
        .automations
        .singleWhere((known) => known.setup.trigger?.table == own);
    expect((table.template, kept.template), (template, template));
    final templates = kit.workspace.templates;
    final all = kit.workspace.tables.value;
    expect(all.map((known) => known.id), contains(own));
    expect(templates.offered(all), isNot(contains(table)));
    expect(templates.offered(all, page: kit.page), isNot(contains(table)));
    expect(templates.offered(all, page: template), contains(table));
    expectNone(inSidebar('Of the template'));

    await tap(tester, find.byKey(const Key('sidebar automations')));
    expectNone(find.byKey(Key('automation ${kept.id}')));
    await tap(tester, find.byTooltip('Close'));
    kit.workspace.showAutomation!(kept.id);
    await tester.pumpAndSettle();
    expectOne(find.textContaining('This Automation belongs to a template.'));
    final on = find.byKey(const Key('automation on'));
    expect(tester.widget<Switch>(on).onChanged, isNull);
    final test = tester.widget<SecondaryButton>(
      find.widgetWithText(SecondaryButton, 'Test'),
    );
    expect(test.onPressed, isNull);
    expect(test.disabledReason, startsWith('This Automation belongs to a '));
  });
}
