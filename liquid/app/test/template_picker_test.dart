import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart' show Menu;
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';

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
      rowWith('$name $at', {'$name name': cell(.text, text: '$name $at')}),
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

  Finder entry(String id) => find.byKey(ValueKey('pick $id'));

  Future<void> inPicker(WidgetTester tester, String id, String action) async {
    await pick(tester);
    await tester.tapAt(tester.getCenter(entry(id)), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, find.text(action).last);
  }

  Future<void> goInside(WidgetTester tester, String title) async {
    await tap(tester, find.byKey(const Key('template parts')));
    await tap(tester, inside(find.byType(Menu), find.text(title)));
  }

  List<String> pages() => [
    for (final page in kit.core.pagesOf(area())) page.title,
  ];

  testWidgets('a click on a template makes its Page, and Undo takes only that '
      'back', (tester) async {
    await show(tester);
    await pick(tester);
    await tap(tester, entry(shipped('Ticket board')));
    expectNone(find.byKey(const Key('template picker')));
    final made = kit.applied(.createPageFrom).single;
    expect((made.area, made.template), (area(), shipped('Ticket board')));
    expect(kit.workspace.open.value?.page, named('Ticket board'));
    expectOne(mentioning(['Ticket board', '2 Tables', '1 Automation']));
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

  testWidgets('a double click or a held Enter on a template makes one Page', (
    tester,
  ) async {
    await show(tester);
    await pick(tester);
    final row = entry(shipped('CRM'));
    final at = tester.getCenter(row);
    await tester.tapAt(at);
    await tester.pump(const Duration(milliseconds: 40));
    await tester.tapAt(at);
    await tester.pumpAndSettle();
    expect(kit.applied(.createPageFrom), hasLength(1));
    final views = kit.core.viewsOf(named('CRM'));
    expect(
      views.where((view) => view.kind == .database).map((view) => view.title),
      ['Deals', 'Companies', 'People', 'Handovers'],
    );
    await pick(tester);
    await tabTo(tester, row);
    await tester.sendKeyDownEvent(.enter);
    for (final wait in [500, 40, 40]) {
      await tester.pump(Duration(milliseconds: wait));
      await tester.sendKeyRepeatEvent(.enter);
    }
    await tester.sendKeyUpEvent(.enter);
    await tester.pumpAndSettle();
    expect(kit.applied(.createPageFrom), hasLength(2));
  });

  testWidgets('a deleted template from Liquid leaves the lists and can be '
      'brought back', (tester) async {
    await show(tester);
    final board = shipped('Ticket board');
    await inPicker(tester, board, 'Delete');
    expectNone(find.byKey(const Key('template picker')));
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
    expectOne(inside(entry(board), find.byTooltip('More actions')));
    expect(kit.applied(.createPageFrom), isEmpty);
  });

  testWidgets('the menu of a template from Liquid opens from the search field '
      'and Edit template turns it into your own', (tester) async {
    await show(tester);
    final board = shipped('Ticket board');
    await pick(tester);
    await typeInto(tester, find.byKey(const Key('template search')), 'ticket');
    await chord(tester, .shiftLeft, .f10);
    expectNone(find.text('Duplicate'));
    await key(tester, .escape);
    expectOne(find.byKey(const Key('template picker')));
    await chord(tester, .shiftLeft, .f10);
    await tap(tester, find.text('Edit template'));
    final edited = kit.applied(.editTemplate).single;
    expect((edited.template, edited.area), (board, area()));
    expect(kit.workspace.open.value?.page, edited.id);
    expectOne(find.byKey(const Key('template line')));
  });

  testWidgets('the picker edits, duplicates and deletes a template of your '
      'own with Undo', (tester) async {
    await show(tester);
    addPage('Inside', parent: kit.page);
    await tester.pumpAndSettle();
    await kit.workspace.templates.save(kit.page);
    await tester.pumpAndSettle();
    final own = named('Wins', template: true);
    List<String> listed() => [
      for (final entry in kit.workspace.templates.own) entry.id,
    ];
    await kit.workspace.openPageById(kit.page);
    await inPicker(tester, own, 'Edit template');
    expect(kit.workspace.open.value?.page, own);
    await tester.binding.setSurfaceSize(const Size(400, 360));
    await tester.pumpAndSettle();
    expectOne(find.text('New Page from template'));
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    await tester.pumpAndSettle();
    await inPicker(tester, own, 'Duplicate');
    final copy = kit.workspace.open.value!.page;
    expect(listed(), unorderedEquals([own, copy]));
    await inPicker(tester, own, 'Move to Trash');
    expectNone(find.byKey(const Key('template picker')));
    expect(listed(), [copy]);
    await tap(tester, find.byKey(const Key('status undo')));
    expect(listed(), unorderedEquals([own, copy]));
  });

  testWidgets('a template leads to its subpages and Tables and back, while '
      'the sidebar keeps its folds', (tester) async {
    await show(tester, title: 'Board', parts: [_table('Tickets')]);
    addPage('Notes', parent: kit.page);
    await tester.pumpAndSettle();
    await kit.workspace.templates.save(kit.page);
    final template = named('Board', template: true);
    kit.workspace.toggleFold(area());
    await tester.pumpAndSettle();
    await goInside(tester, 'Notes');
    expect(kit.workspace.open.value?.page, isNot(template));
    expectOne(
      find.text(
        'This Page belongs to the template “Board” and comes along with it.',
      ),
    );
    await goInside(tester, 'Tickets');
    expect(
      kit.workspace.open.value?.table,
      kit.core.viewsOf(template).single.block,
    );
    await goInside(tester, 'Board');
    expect(kit.workspace.open.value?.page, template);
    expect(kit.workspace.folded.value, {area()});
    await kit.workspace.openPageById(kit.page);
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('template parts')));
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
    expectTexts([
      'Saved “Triage” as a template with the 2 Pages inside: each new Page '
          'gets its own “Tickets” and “Epics” without the rows and uses the '
          'same “Customers”; 1 Automation comes along, switched off',
      'This is a template. Pages made from it use the same “Customers”.',
    ]);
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

  testWidgets('an App that stays shared is not called a Table', (tester) async {
    await show(tester, title: 'Triage', parts: const [AppPart('Habits')]);
    addPage('Sales');
    kit.change(
      mutation(
        .addAppView,
        page: named('Sales'),
        block: kit.views.single.block,
        text: 'Habits',
      ),
    );
    await tester.pumpAndSettle();
    await rowMenu(tester, 'Triage', 'Save as template');
    final line = inside(
      find.byKey(const Key('template line')),
      find.textContaining('Habits'),
    );
    expectOne(line);
    expect(tester.widget<Text>(line).data, isNot(contains('Table')));
  });

  testWidgets('a template that comes along is not listed for general use', (
    tester,
  ) async {
    await show(tester, title: 'Board', parts: [_table('Tickets')]);
    final tickets = kit.blockAt(0);
    addPage('Report', showing: tickets);
    await tester.pumpAndSettle();
    final templates = kit.workspace.templates;
    await templates.save(named('Report'));
    kit.change(mutation(.deletePage, page: named('Report')));
    automate('Begin', tickets, makes: named('Report', template: true));
    await tester.pumpAndSettle();
    await templates.save(kit.page);
    await tester.pumpAndSettle();
    final board = named('Board', template: true);
    final own = kit.core.pagesOf(area()).singleWhere((p) => p.parent == board);
    expect(templates.listed.map((entry) => entry.id), isNot(contains(own.id)));
    await goInside(tester, 'Report');
    expectOne(mentioning(['belongs to', 'Board', 'comes along']));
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
    await tap(tester, inSidebar('Tables'));
    expectNone(inSidebar('Of the template'));
    await tap(tester, inSidebar('Tables'));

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
