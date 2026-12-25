import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';
import 'row_pages_kit.dart';

void main() {
  late TicketKit kit;
  late String area;
  late String template;

  Future<String> made(BridgeMutation change) async =>
      (await kit.workspace.apply(change)).page!;

  Future<void> begin(WidgetTester tester) async {
    kit = TicketKit();
    await kit.showTickets(tester);
    area = kit.workspace.areaOfPage(kit.page)!;
    final page = await made(
      mutation(.createPage, area: area, text: 'Ticket notes'),
    );
    kit.change(mutation(.addSection, page: page, text: 'Steps to repeat'));
    template = await made(mutation(.duplicatePage, page: page, on: true));
    kit.change(mutation(.renamePage, page: template, text: 'Report'));
    await tester.pumpAndSettle();
  }

  Future<void> menu(WidgetTester tester) async {
    kit.workspace.openTable(kit.tickets);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('table actions')));
  }

  Future<void> choose(WidgetTester tester, String choice) async {
    await menu(tester);
    await tap(tester, find.text('Page template'));
    await tap(tester, find.byKey(Key('page template $choice')));
  }

  testWidgets('the menu of a Table sets its Page template, and a row nobody '
      'has written on shows it without a write until somebody types', (
    tester,
  ) async {
    await begin(tester);
    await menu(tester);
    expectOne(find.text('None'));
    await tap(tester, find.text('Page template'));
    await tap(tester, find.byKey(Key('page template $template')));
    await tap(tester, find.byKey(const Key('table actions')));
    expectOne(inside(find.byType(Menu), find.text('Report')));
    await key(tester, .escape);

    final written = kit.core.applied.length;
    await kit.openRow(tester, kit.tickets, 't2');
    expectOne(sectionText('Steps to repeat'));
    expect(kit.core.applied.length, written);
    expect(kit.placeOf('t2').written, isFalse);

    kit.change(mutation(.addSection, page: template, text: 'Seen on'));
    await tester.pumpAndSettle();
    expectOne(sectionText('Seen on'));

    await place(tester, 0, (para: 0, offset: 0));
    await typeIn(tester, 'A');
    expect(kit.placeOf('t2').written, isTrue);
    expect(kit.placeOf('t1').written, isFalse);
    kit.change(mutation(.addSection, page: template, text: 'Later'));
    await tester.pumpAndSettle();
    expectNone(sectionText('Later'));

    await choose(tester, 'none');
    await kit.openRow(tester, kit.tickets, 't1');
    expectNone(sectionText('Steps to repeat'));
    await kit.openRow(tester, kit.tickets, 't2');
    expectOne(sectionText('ASeen on'));
    expectOne(sectionText('Steps to repeat'));
  });

  testWidgets('the menu says where a template of another Area lies, and that a '
      'deleted one leaves the Pages empty', (tester) async {
    await begin(tester);
    await choose(tester, template);
    final other = (await kit.workspace.apply(
      mutation(.createArea, text: 'Office'),
    )).area!;
    final page = await made(
      mutation(.createPage, area: other, text: 'Minutes'),
    );
    final away = await made(mutation(.duplicatePage, page: page, on: true));
    await tester.pumpAndSettle();
    await choose(tester, away);
    await tap(tester, find.byKey(const Key('table actions')));
    expectOne(find.textContaining('It lies in Office.'));
    await key(tester, .escape);

    kit.change(mutation(.deletePage, page: away));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('table actions')));
    expectOne(find.textContaining('Deleted. The Pages of rows'));
  });

  testWidgets('the menu says that a template has outgrown the limit, and the '
      'Pages go on showing it', (tester) async {
    await begin(tester);
    await choose(tester, template);
    for (var more = 0; more < 199; more++) {
      kit.change(mutation(.addSection, page: template, text: 'More $more'));
    }
    await menu(tester);
    expectNone(find.textContaining('more than 200 Blocks'));
    await key(tester, .escape);

    kit.change(mutation(.addSection, page: template, text: 'One too many'));
    await menu(tester);
    expectOne(find.textContaining('Report. It has more than 200 Blocks now.'));
    await key(tester, .escape);
    await kit.openRow(tester, kit.tickets, 't2');
    expectOne(sectionText('One too many'));
  });

  testWidgets('the first keystroke on a Page that shows its template moves '
      'neither the caret nor the page', (tester) async {
    await begin(tester);
    await choose(tester, template);
    for (var more = 60; more > 0; more--) {
      kit.change(mutation(.addSection, page: template, text: 'Step $more'));
    }
    await kit.openRow(tester, kit.tickets, 't2');
    final page = tester.widget<CustomScrollView>(
      find.byWidgetPredicate(
        (widget) => widget is CustomScrollView && widget.controller != null,
      ),
    );
    final scroll = page.controller!.position;
    scroll.jumpTo(600);
    await tester.pumpAndSettle();
    final middle = tester.getCenter(find.byWidget(page)).dy;
    final editor = tester
        .stateList<SectionEditorState>(find.byType(SectionEditor))
        .firstWhere(
          (editor) =>
              tester.getTopLeft(find.byWidget(editor.widget)).dy > middle,
        );
    final block = find.byKey(editor.widget.key!);
    final line = editor.model.field.text;
    editor.place((para: 0, offset: 4));
    editor.focus.requestFocus();
    await tester.pumpAndSettle();
    expect(kit.placeOf('t2').written, isFalse);
    final (at, top) = (scroll.pixels, tester.getTopLeft(block));
    final caret = editor.caretRect()!;

    void stays() {
      expect(scroll.pixels, at);
      expect(tester.state<SectionEditorState>(block), same(editor));
      expect(tester.getTopLeft(block), top);
      expect(editor.focus.hasFocus, isTrue);
      final now = editor.caretRect()!;
      expect((now.top, now.height), (caret.top, caret.height));
      expect(now.left, greaterThan(caret.left));
    }

    strike(tester, 's');
    for (var frame = 0; frame < 10; frame++) {
      await tester.pump(const Duration(milliseconds: 16));
      stays();
    }
    await tester.pumpAndSettle();
    stays();
    expect(kit.placeOf('t2').written, isTrue);
    await typeIn(tester, '!');
    stays();
    expectOne(sectionText(line.replaceFirst('Step', 'Steps!')));
  });

  testWidgets('a written Page and several selected rows start again from the '
      'template, and one Undo brings the text back', (tester) async {
    await begin(tester);
    Future<void> open(String row) => kit.openRow(tester, kit.tickets, row);
    Future<void> write(String row, String text) async {
      kit.change(mutation(.addSection, page: kit.pageOf(row), text: text));
      await tester.pumpAndSettle();
    }

    await write('t1', 'Called on Monday');
    await open('t1');
    await tap(tester, find.byKey(const Key('page menu')));
    expectNone(find.byKey(const Key('start page again')));
    await key(tester, .escape);
    await choose(tester, template);
    await open('t2');
    await tap(tester, find.byKey(const Key('page menu')));
    expectNone(find.byKey(const Key('start page again')));
    await key(tester, .escape);

    await open('t1');
    expectNone(sectionText('Steps to repeat'));
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.byKey(const Key('start page again')));
    expectOne(sectionText('Steps to repeat'));
    expectNone(sectionText('Called on Monday'));
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expectNone(sectionText('Steps to repeat'));
    expectOne(sectionText('Called on Monday'));

    await write('t2', 'Answered');
    kit.workspace.openTable(kit.tickets);
    await tester.pumpAndSettle();
    await tester.tap(find.text('CSV export breaks'));
    await tester.pumpAndSettle();
    await chord(tester, .shiftLeft, .arrowDown);
    await tester.tapAt(
      tester.getCenter(find.text('Quotes are lost')),
      kind: .mouse,
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Start 2 Pages again from the template'));
    for (final row in ['t1', 't2']) {
      await open(row);
      expectOne(sectionText('Steps to repeat'));
      expectNone(sectionText('Called on Monday'));
      expectNone(sectionText('Answered'));
    }
  });

  testWidgets('deleting a template names the Tables that show it', (
    tester,
  ) async {
    await begin(tester);
    await choose(tester, template);
    kit.workspace.open.value = OpenPage(area, template);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.byKey(const Key('delete page')));
    expectOne(find.textContaining('It is the Page template of Tickets.'));
    await tap(tester, find.text('Cancel'));
    expect(kit.core.pagesOf(area).map((page) => page.id), contains(template));
  });

  testWidgets('a View of the Table has the same choice, and a View over '
      'several Tables has none', (tester) async {
    await begin(tester);
    await tap(tester, find.byKey(const Key('view actions')).first);
    await tap(tester, find.text('Page template'));
    await tap(tester, find.byKey(Key('page template $template')));
    expect(kit.core.database(kit.tickets).pageTemplate, template);

    kit.change(
      mutation(
        .setViewTables,
        page: kit.page,
        view: kit.views.first.id,
        tables: [kit.tickets, kit.epics],
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('view actions')).first);
    expectNone(find.text('Page template'));
  });
}
