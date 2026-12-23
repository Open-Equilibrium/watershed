import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/templates.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspace_templates.dart';

import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

const _board = BridgeTemplateEntry(
  id: 'board',
  title: 'Ticket board',
  icon: '',
  removed: false,
);

const _brings = BridgeTemplatePreview(
  title: 'Ticket board',
  about: 'Tickets for a small team.',
  pages: [],
  tables: [
    BridgePreviewTable(name: 'Tickets', fields: 6, links: ['Epics']),
    BridgePreviewTable(name: 'Epics', fields: 2, links: []),
  ],
  shared: ['Customers'],
  views: [
    BridgePreviewView(name: '', layout: BridgeLayout.board, by: 'Status'),
    BridgePreviewView(name: 'Open', layout: BridgeLayout.table),
    BridgePreviewView(name: 'Load', by: 'Person'),
  ],
  automations: [
    BridgePreviewAutomation(
      name: 'Assign a ticket',
      missing: [BridgeMissing.project, BridgeMissing.access],
    ),
  ],
  board: [
    BridgePreviewColumn(
      option: BridgeOption(id: 'ready', name: 'Ready', color: 1),
      cards: ['Your first ticket'],
    ),
  ],
);

BridgeTemplateChoice _part(
  String id,
  String name, {
  bool own = true,
  int elsewhere = 0,
  int rows = 0,
  String? under,
  bool always = false,
}) => BridgeTemplateChoice(
  id: id,
  name: name,
  icon: '',
  app: false,
  rows: rows,
  own: own,
  always: always,
  elsewhere: elsewhere,
  under: under,
);

void main() {
  final kit = PageKit(statusBar: true);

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

  Future<String> titled(WidgetTester tester, String title) async {
    await kit.show(tester, const [TextPart('Wins')]);
    kit.fake.applied.clear();
    final area = kit.workspace.areaOfPage(kit.page)!;
    await kit.workspace.rename(kit.page, title);
    await tester.pumpAndSettle();
    return area;
  }

  testWidgets('Save as template lists it under Templates, and it makes '
      'new Pages from the area’s + and its own header', (tester) async {
    final area = await titled(tester, 'Weekly review');
    await rowMenu(tester, 'Weekly review', 'Save as template');
    final template = kit.fake.pages[area]!.last;
    expect(template.template, isTrue);
    expectOne(find.byKey(const Key('fold Templates')));
    expect(
      find.byKey(ValueKey('template ${template.id}')),
      findsOneWidget,
      reason: 'listed under Templates',
    );
    expect(
      inside(find.byType(Sidebar), find.byKey(ValueKey(template.id))),
      findsNothing,
      reason: 'not among the area’s Pages',
    );
    expect(kit.workspace.open.value?.page, template.id);
    expectOne(find.byKey(const Key('template line')));

    await tap(tester, find.byKey(const Key('use template')));
    final made = kit.fake.pages[area]!.last;
    expect((made.title, made.template), ('Weekly review', false));
    expect(kit.workspace.open.value?.page, made.id);

    await areaMenu(tester);
    await tap(tester, find.byKey(const Key('from template')));
    await tap(tester, find.byKey(ValueKey('pick ${template.id}')));
    await tap(tester, find.byKey(const Key('make from template')));
    final again = kit.fake.pages[area]!.last;
    expect(again.id, isNot(made.id));
    expect(
      kit.fake.applied
          .where((m) => m.kind == BridgeMutationKind.createPageFrom)
          .map((m) => (m.area, m.template)),
      [(area, template.id), (area, template.id)],
    );
  });

  testWidgets('/ and a template’s name put its Blocks into the Page', (
    tester,
  ) async {
    final area = await titled(tester, 'Weekly review');
    final page = kit.page;
    await rowMenu(tester, 'Weekly review', 'Save as template');
    final template = kit.fake.pages[area]!.last;
    kit.workspace.open.value = OpenPage(area, page);
    await tester.pumpAndSettle();
    await place(tester, 0, (para: 0, offset: 4));
    await key(tester, LogicalKeyboardKey.enter);
    await typeIn(tester, '/');
    await typeIn(tester, 'weekly');
    expect(find.text('Template'), findsWidgets);
    await key(tester, LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(kit.fake.inserted.single.$1, page);
    expect(kit.fake.inserted.single.$3, template.id);
  });

  Future<String> withBoard(WidgetTester tester) async {
    await kit.show(
      tester,
      const [TextPart('Wins')],
      before: () => kit.fake
        ..shipped.add(_board)
        ..previews['board'] = _brings,
    );
    kit.fake.applied.clear();
    return kit.workspace.areaOfPage(kit.page)!;
  }

  testWidgets('a template from Liquid says what it makes before it makes a '
      'Page', (tester) async {
    final area = await withBoard(tester);
    await tap(tester, inSidebar('Ticket board'));
    expectOne(find.byKey(const Key('template picker')));
    for (final said in [
      'Tickets for a small team.',
      'Your first ticket',
      '2 Tables  Tickets with 6 fields, Epics with 2. Tickets link to Epics.',
      'The same Table  Customers. Nothing of it is copied.',
      '3 Views  Board by Status, Open, Load',
      '1 Automation, off  Assign a ticket. Needs a project and an access '
          'before you can switch it on.',
    ]) {
      expectOne(find.text(said, findRichText: true));
    }
    expect(kit.fake.applied, isEmpty);

    await tap(tester, find.byKey(const Key('make from template')));
    expectNone(find.byKey(const Key('template picker')));
    final made = kit.applied(BridgeMutationKind.createPageFrom).single;
    expect((made.area, made.template), (area, 'board'));
    expect(kit.workspace.open.value?.page, made.id);
    expectOne(find.text('Made “Ticket board” with 2 Tables and 1 Automation'));
    await tap(tester, find.byKey(const Key('status undo')));
    expect(kit.fake.undos, 1);
  });

  testWidgets('the picker is searched and used by keyboard alone', (
    tester,
  ) async {
    await withBoard(tester);
    await kit.workspace.templates.save(kit.page, nothingCopied);
    await kit.workspace.rename(kit.fake.pages.values.single.last.id, 'Weekly');
    await tester.pumpAndSettle();
    kit.fake.applied.clear();
    await tap(tester, inSidebar('Ticket board'));
    final search = find.byKey(const Key('template search'));
    await typeInto(tester, search, 'nothing like it');
    expectOne(find.text('No template found'));
    await typeInto(tester, search, '');
    await key(tester, LogicalKeyboardKey.arrowUp);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    final made = kit.applied(BridgeMutationKind.createPageFrom).single;
    expect(made.template, isNot('board'));
  });

  testWidgets('a deleted template from Liquid leaves the lists and can be '
      'brought back', (tester) async {
    await withBoard(tester);
    await rowMenu(tester, 'Ticket board', 'Delete template');
    expectNone(inSidebar('Ticket board'));
    expectOne(find.text('Deleted the template “Ticket board”'));
    await kit.workspace.templates.save(kit.page, nothingCopied);
    await tester.pumpAndSettle();

    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyK);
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
    await tap(tester, find.byKey(const ValueKey('pick board')));
    await tap(tester, find.byKey(const Key('bring back template')));
    expect(
      kit
          .applied(BridgeMutationKind.setTemplateRemoved)
          .map((change) => change.on_),
      [true, false],
    );
    expectOne(find.byKey(const Key('make from template')));
  });

  testWidgets('Edit template turns one from Liquid into your own and opens '
      'it', (tester) async {
    final area = await withBoard(tester);
    await rowMenu(tester, 'Ticket board', 'Edit template');
    final edited = kit.applied(BridgeMutationKind.editTemplate).single;
    expect((edited.template, edited.area), ('board', area));
    expect(kit.workspace.open.value?.page, edited.id);
    expectOne(find.byKey(const Key('template line')));
    expectOne(inSidebar('Ticket board'));
  });

  testWidgets('saving asks per Table what a new Page gets, and says which '
      'Automations come along', (tester) async {
    await titled(tester, 'Ticket board');
    kit.fake
      ..choicesOf[kit.page] = BridgeTemplateChoices(
        pages: const ['How we triage', 'Release checklist'],
        parts: [
          _part('t1', 'Tickets', rows: 48),
          _part('t2', 'Epics', rows: 1, under: 't1'),
          _part('t3', 'Customers', own: false, elsewhere: 2, rows: 9),
        ],
      )
      ..broughtBy = const [
        BridgeTemplateAutomation(name: 'Assign a ticket', forRows: false),
        BridgeTemplateAutomation(
          name: 'Tell the customer',
          staysFor: 'Customers',
          forRows: false,
        ),
      ];
    await rowMenu(tester, 'Ticket board', 'Save as template');
    for (final said in [
      'Only this Page shows it',
      'Tickets link to it',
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

    await tap(tester, find.byKey(const ValueKey('rows t2')));
    await tap(tester, find.byKey(const Key('copy pages')));
    await tap(
      tester,
      inside(
        find.byKey(const ValueKey('part t1')),
        find.text('The same Table'),
      ),
    );
    expectNone(find.byKey(const ValueKey('rows t1')));
    const wanted = BridgeCopiedPart(id: 't2', app: false, rows: true);
    void expectWanted(BridgeCopied copied) {
      expect(copied.pages, false);
      expect(copied.parts, [wanted]);
    }

    expectWanted(kit.fake.copiesAsked.last);
    await tap(tester, find.byKey(const Key('keep template')));
    final saved = kit.applied(BridgeMutationKind.duplicatePage).single;
    expect(saved.on_, true);
    expectWanted(saved.copied!);
    expect(kit.workspace.open.value?.page, saved.id);
  });

  testWidgets('a Table of the template around a Page is always its own copy', (
    tester,
  ) async {
    await titled(tester, 'Part');
    kit.fake.choicesOf[kit.page] = BridgeTemplateChoices(
      pages: const [],
      parts: [_part('t1', 'Tickets', always: true, elsewhere: 1, rows: 4)],
    );
    await rowMenu(tester, 'Part', 'Save as template');
    expectOne(find.text('It belongs to the template this Page is in'));
    expectOne(find.text('Its own copy'));
    expectNone(find.text('The same Table'));
    await tap(tester, find.byKey(const ValueKey('rows t1')));
    await tap(tester, find.byKey(const Key('keep template')));
    final saved = kit.applied(BridgeMutationKind.duplicatePage).single;
    expect(saved.copied!.parts, [
      const BridgeCopiedPart(id: 't1', app: false, rows: true),
    ]);
  });

  testWidgets('a template that shares a Table says so and offers its own '
      'copy instead', (tester) async {
    await titled(tester, 'Invoices');
    const own = 'invoice-template';
    kit.fake.choicesOf[own] = BridgeTemplateChoices(
      pages: const [],
      parts: [_part('t3', 'Customers', own: false, elsewhere: 1)],
    );
    kit.fake.pages.values.single.add(
      const BridgePage(
        id: own,
        title: 'Invoice',
        icon: '',
        template: true,
        protected: false,
      ),
    );
    kit.fake.announce(
      BridgeResource(
        kind: BridgeResourceKind.pages,
        area: kit.fake.pages.keys.single,
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, inSidebar('Invoice'));
    expectOne(
      find.text(
        'This is a template. Pages made from it show the same Table: '
        'Customers.',
      ),
    );
    await tap(tester, find.byKey(const Key('change template')));
    expectOne(find.text('1 other Page shows it'));
    await tap(tester, find.text('Its own copy'));
    await tap(tester, find.byKey(const Key('keep template')));
    final changed = kit.applied(BridgeMutationKind.setTemplateTables).single;
    expect(changed.page, own);
    expect(changed.copied!.parts.single.id, 't3');
  });

  testWidgets('what belongs to a template is found only in it', (tester) async {
    await kit.show(tester, [const TablePart([])]);
    await kit.workspace.templates.save(kit.page, nothingCopied);
    final template = kit.workspace.open.value!.page;
    final table = BridgeTable(
      id: 'own',
      area: kit.fake.areas.single.id,
      name: 'Template Tickets',
      icon: '',
      protected: false,
      template: template,
    );
    kit.fake
      ..tables.add(table)
      ..automations.add(
        BridgeWorkspaceAutomation(
          id: 'a1',
          setup: const BridgeAutomationSetup(
            name: 'Assign a ticket',
            trigger: BridgeTrigger(
              kind: BridgeTriggerKind.rowAdded,
              table: 'own',
            ),
            conditions: [],
            steps: [],
          ),
          on_: false,
          owner: 'own',
          role: canEdit,
          template: template,
          missing: const [],
        ),
      )
      ..announce(const BridgeResource(kind: BridgeResourceKind.tables))
      ..announce(const BridgeResource(kind: BridgeResourceKind.automations));
    await tester.pumpAndSettle();
    final templates = kit.workspace.templates;
    final all = kit.workspace.tables.value;
    expect(all.map((known) => known.id), contains('own'));
    expect(templates.offered(all), isNot(contains(table)));
    expect(templates.offered(all, page: kit.page), isNot(contains(table)));
    expect(templates.offered(all, page: template), contains(table));
    expectNone(inSidebar('Template Tickets'));

    await tap(tester, find.byKey(const Key('sidebar automations')));
    expectNone(find.byKey(const Key('automation a1')));
    await tap(tester, find.byTooltip('Close'));
    kit.workspace.showAutomation!('a1');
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
