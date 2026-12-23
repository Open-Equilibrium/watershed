import 'package:flutter/gestures.dart';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/templates.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspace_templates.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

BridgeField _field(String id, String name, [BridgeFieldKind kind = .text]) =>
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

  testWidgets('a template from Liquid says what it makes before it makes a '
      'Page', (tester) async {
    await show(tester);
    await tap(tester, inSidebar('Ticket board'));
    expectOne(find.byKey(const Key('template picker')));
    for (final said in [
      'Plan work on a board and give a ticket to an agent with one click.',
      'Your first ticket',
      '2 Tables  Tickets with 7 fields, Epics with 4. Tickets link to Epics.',
      '3 Views  Board by Status, Table, Calendar by Due',
      '1 Automation, off  Assign a ticket. Needs a project and an access '
          'before you can switch it on.',
    ]) {
      expectOne(find.text(said, findRichText: true));
    }
    expect(kit.applied(.createPageFrom), isEmpty);

    await tap(tester, find.byKey(const Key('make from template')));
    expectNone(find.byKey(const Key('template picker')));
    final made = kit.applied(.createPageFrom).single;
    expect((made.area, made.template), (area(), shipped('Ticket board')));
    expect(kit.workspace.open.value?.page, named('Ticket board'));
    expectOne(find.text('Made “Ticket board” with 2 Tables and 1 Automation'));
    await tap(tester, find.byKey(const Key('status undo')));
    expect(kit.core.pagesOf(area()).map((page) => page.title), ['Wins']);
    expect(kit.core.tables, isEmpty);
  });

  testWidgets('the picker is searched and used by keyboard alone', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, inSidebar('Ticket board'));
    final search = find.byKey(const Key('template search'));
    await typeInto(tester, search, 'nothing like it');
    expectOne(find.text('No template found'));
    await typeInto(tester, search, '');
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
    await kit.workspace.templates.save(kit.page, nothingCopied);
    await tester.pumpAndSettle();

    await chord(tester, .metaLeft, .keyK);
    await tester.enterText(find.byType(TextField).last, '>New Page from');
    await tester.pumpAndSettle();
    expectNone(
      find.textContaining('New Page from “Ticket board”', findRichText: true),
    );
    await tap(
      tester,
      find.textContaining('New Page from “', findRichText: true).first,
    );
    await tap(tester, find.byKey(const Key('show removed')));
    await tap(tester, find.byKey(ValueKey('pick $board')));
    await tap(tester, find.byKey(const Key('bring back template')));
    expect(kit.applied(.setTemplateRemoved).map((change) => change.on_), [
      true,
      false,
    ]);
    expectOne(find.byKey(const Key('make from template')));
  });

  testWidgets('Edit template turns one from Liquid into your own and opens '
      'it', (tester) async {
    await show(tester);
    final board = shipped('Ticket board');
    await rowMenu(tester, 'Ticket board', 'Edit template');
    final edited = kit.applied(.editTemplate).single;
    expect((edited.template, edited.area), (board, area()));
    expect(kit.workspace.open.value?.page, edited.id);
    expectOne(find.byKey(const Key('template line')));
    expectOne(inSidebar('Ticket board'));
  });

  testWidgets('saving asks per Table what a new Page gets, and says which '
      'Automations come along', (tester) async {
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
    for (final title in ['Sales', 'Support']) {
      addPage(title, showing: customers);
    }
    automate('Assign a ticket', tickets);
    automate('Tell the customer', tickets, adds: customers);
    await tester.pumpAndSettle();
    await rowMenu(tester, 'Triage', 'Save as template');
    for (final said in [
      'Only this Page shows it',
      'Tickets use it',
      '2 other Pages show it',
      'Nothing is copied',
    ]) {
      expectOne(find.text(said));
    }
    final brought = find.byKey(const Key('brought automations'));
    for (final said in [
      '1 Automation comes along, switched off: Assign a ticket',
      '1 stays here: Tell the customer. It uses Customers, which is not '
          'copied. ',
    ]) {
      expectOne(inside(brought, find.text(said, findRichText: true)));
    }

    await tap(tester, find.byKey(ValueKey('rows ${kit.id('epics')}')));
    await tap(tester, find.byKey(const Key('copy pages')));
    await tap(
      tester,
      inside(
        find.byKey(ValueKey('part $tickets')),
        find.text('The same Table'),
      ),
    );
    expectNone(find.byKey(ValueKey('rows $tickets')));
    final wanted = BridgeCopiedPart(
      id: kit.id('epics'),
      app: false,
      rows: true,
    );
    void expectWanted(BridgeCopied copied) {
      expect(copied.pages, false);
      expect(copied.parts, [wanted]);
    }

    expectWanted(
      kit.core.called('template_automations').last['copied'] as BridgeCopied,
    );
    await tap(tester, find.byKey(const Key('keep template')));
    final saved = kit.applied(.duplicatePage).single;
    expect(saved.on_, true);
    expectWanted(saved.copied!);
    expect(kit.workspace.open.value?.page, saved.id);
  });

  testWidgets('a Table of the template around a Page is always its own copy', (
    tester,
  ) async {
    await show(tester, title: 'Board', parts: [_table('Tickets', rows: 4)]);
    addPage('Part', parent: kit.page, showing: kit.blockAt(0));
    final board = kit.page;
    await kit.workspace.templates.save(
      board,
      BridgeCopied(
        pages: true,
        parts: [BridgeCopiedPart(id: kit.blockAt(0), app: false, rows: true)],
      ),
    );
    kit.change(mutation(.deletePage, page: board));
    await tester.pumpAndSettle();
    final part = kit.core
        .pagesOf(area())
        .singleWhere((page) => page.title == 'Part');
    kit.workspace.open.value = OpenPage(area(), part.id);
    await tester.pumpAndSettle();
    final own = kit.core.viewsOf(part.id).single.block;
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.byKey(const Key('save as template')));
    expectOne(find.text('It belongs to the template this Page is in'));
    expectOne(find.text('Its own copy'));
    expectNone(find.text('The same Table'));
    await tap(tester, find.byKey(ValueKey('rows $own')));
    await tap(tester, find.byKey(const Key('keep template')));
    final saved = kit.applied(.duplicatePage).last;
    expect(saved.copied!.parts, [
      BridgeCopiedPart(id: own, app: false, rows: true),
    ]);
  });

  testWidgets('a template that shares a Table says so and offers its own '
      'copy instead', (tester) async {
    await show(
      tester,
      title: 'Invoices',
      parts: [
        _table('Customers', rows: 1),
        const ChartPart(BridgeChartSetup(kind: .bar, value: .count)),
      ],
    );
    final customers = kit.blockAt(0);
    await kit.workspace.templates.save(kit.page, nothingCopied);
    final own = named('Invoices', template: true);
    kit.change(mutation(.renamePage, page: own, text: 'Invoice'));
    await tester.pumpAndSettle();
    await tap(tester, inSidebar('Invoice'));
    expectOne(
      find.text(
        'This is a template. Pages made from it show the same Table: '
        'Customers.',
      ),
    );
    await tap(tester, inSidebar('Ticket board'));
    await tap(tester, find.byKey(ValueKey('pick $own')));
    for (final said in [
      'The same Table  Customers. Nothing of it is copied.',
      '2 Views  Table, Chart',
    ]) {
      expectOne(find.text(said, findRichText: true));
    }
    await key(tester, .escape);
    await tap(tester, find.byKey(const Key('change template')));
    expectOne(find.text('1 other Page shows it'));
    await tap(tester, find.text('Its own copy'));
    await tap(tester, find.byKey(const Key('keep template')));
    final changed = kit.applied(.setTemplateTables).single;
    expect(changed.page, own);
    expect(changed.copied!.parts.single.id, customers);
  });

  testWidgets('a template of an Automation comes along and is found only in '
      'its template', (tester) async {
    await show(tester, title: 'Board', parts: [_table('Tickets')]);
    final tickets = kit.blockAt(0);
    addPage('Report', showing: tickets);
    await tester.pumpAndSettle();
    await kit.workspace.templates.save(named('Report'), nothingCopied);
    kit.change(mutation(.deletePage, page: named('Report')));
    final report = named('Report', template: true);
    automate('Begin the report', tickets, makes: report);
    await tester.pumpAndSettle();
    await rowMenu(tester, 'Board', 'Save as template');
    expectOne(
      find.text(
        '1 template comes along: Report. The Pages made from it show the '
        'copied Tables.',
        findRichText: true,
      ),
    );
    await tap(tester, find.byKey(const Key('keep template')));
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

    await tap(tester, inSidebar('Ticket board'));
    await tap(tester, find.byKey(ValueKey('pick $template')));
    expectOne(
      find.text(
        '1 template  Report, for the Pages its Automations make.',
        findRichText: true,
      ),
    );
    await tap(tester, find.byKey(const Key('make from template')));
    expect(templates.own.map((entry) => entry.title), [
      'Board',
      'Report',
      'Report 2',
    ]);
  });

  testWidgets('what belongs to a template is found only in it', (tester) async {
    await show(tester, parts: [_table('Tickets')]);
    automate('Assign a ticket', kit.blockAt(0));
    await kit.workspace.templates.save(
      kit.page,
      BridgeCopied(
        pages: false,
        parts: [BridgeCopiedPart(id: kit.blockAt(0), app: false, rows: false)],
      ),
    );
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
