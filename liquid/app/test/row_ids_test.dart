import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';

import 'core_kit.dart';
import 'focus_kit.dart';
import 'row_pages_kit.dart';

void main() {
  _adding();
  _inTheTable();
  _finding();
  _inTexts();
}

void _adding() {
  final panel = find.byKey(const Key('field panel'));
  final ofTickets = find.byKey(const Key('add field')).first;
  final ofEpics = find.byKey(const Key('add field')).last;
  final prefix = inside(panel, find.byKey(const Key('id prefix')));

  final menu = find.byKey(const Key('field menu'));

  Future<void> openKinds(WidgetTester tester, Finder add) async {
    await tap(tester, add);
    await key(tester, .escape);
    await tap(
      tester,
      find.textContaining('Column '),
      buttons: kSecondaryButton,
    );
    await tap(tester, inside(menu, find.byKey(const Key('field kind'))));
  }

  Future<void> choose(WidgetTester tester, Finder add) async {
    await openKinds(tester, add);
    await tap(tester, inside(menu, find.text('ID')));
  }

  testWidgets('adding an ID asks for its prefix, says when it is taken, puts '
      'the numbers first and is offered once', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final requests = kit.change(
      mutation(.createTable, area: kit.core.areas.first.id, text: 'Requests'),
    );
    kit.change(
      mutation(.addIdField, block: requests.block, text: 'ID', prefix: 'REQ'),
    );
    await choose(tester, ofEpics);
    expectOne(inside(panel, find.text('EPI-1, EPI-2, …')));

    await typeInto(tester, prefix, 'r-e q');
    expectOne(inside(panel, find.text('REQ-1, REQ-2, …')));
    await tap(tester, inside(panel, find.text('Add ID')));
    expectOne(find.text('“REQ” is already used in this Workspace.'));

    await typeInto(tester, prefix, 'app');
    await pressDone(tester);
    expectNone(panel);
    final added = kit.applied(.addIdField).last;
    expect((added.text, added.prefix, added.field), ('ID', 'APP', null));
    expectOne(kit.inTable(find.text('APP-1')));
    expect(
      tester.getTopLeft(kit.inTable(find.text('APP-1'))).dx,
      lessThan(
        tester.getTopLeft(kit.inTable(find.text('Reliable exports').last)).dx,
      ),
    );

    await openKinds(tester, ofEpics);
    expectOne(inside(menu, find.text('Checkbox')));
    expectNone(inside(menu, find.text('ID')));
  });

  testWidgets('rows that keep their numbers take none from a column', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final given = kit.change(
      mutation(.addIdField, block: kit.tickets, text: 'ID', prefix: 'APP'),
    );
    kit.change(mutation(.removeField, block: kit.tickets, field: given.field));
    await tester.pumpAndSettle();
    await choose(tester, ofTickets);
    expectNone(inside(panel, find.byKey(const Key('id numbers'))));
    expectOne(
      inside(
        panel,
        find.textContaining('The rows keep the numbers they have.'),
      ),
    );
  });
}

void _inTheTable() {
  testWidgets('the column menu changes the prefix and nothing else about the '
      'type', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester, numbered: true);
    final before = kit.core.applied.length;
    await tap(tester, kit.gridCell('t1', 'id'));
    await tap(tester, kit.gridCell('t1', 'id'));
    await key(tester, .backspace);
    expect(kit.core.applied.length, before);
    final header = around(kit.inTable(find.text('ID')), find.byType(Row));
    await tap(tester, inside(header.first, keyed('column menu')));
    final menu = find.byKey(const Key('field menu'));
    await tap(tester, inside(menu, find.byKey(const Key('field kind'))));
    expectNone(inside(menu, find.byKey(const Key('kind text'))));
    await typeInto(tester, inside(menu, keyed('id prefix')), 'bug');
    await pressDone(tester);
    final written = kit.applied(.setPrefix).single;
    expect((written.field, written.prefix), (kit.id('id'), 'BUG'));
  });
}

void _finding() {}

void _inTexts() {
  final offer = find.byKey(const Key('row offer'));

  Future<TicketKit> show(WidgetTester tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester, numbered: true, written: {'t1': 'We wait'});
    await kit.openRow(tester, kit.tickets, 't1');
    await place(tester, 0, (para: 0, offset: 7));
    return kit;
  }

  testWidgets('a row chosen after @ keeps only its Page', (tester) async {
    final kit = await show(tester);
    await typeIn(tester, ' @app-2');
    expectNone(offer);
    await key(tester, .enter);
    expectOne(inside(find.byType(SectionEditor), find.text('APP-2')));
    final para = editorOf(tester, 0).model.paras.single;
    expect(para.text, 'We wait \uFFFC');
    expect(
      para.marksAt(8)[BridgeMarkKind.mention]?.url,
      'page:${kit.pageOf('t2')}',
    );
    kit.change(mutation(.removeRow, block: kit.tickets, row: kit.id('t2')));
    await tester.pumpAndSettle();
    expectOne(find.text('Deleted Page'));
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expectOne(inside(find.byType(SectionEditor), find.text('Quotes are lost')));
  });

  testWidgets('an ID typed in a text becomes a link to its row', (
    tester,
  ) async {
    final kit = await show(tester);
    await typeIn(tester, ' ISO-9001');
    expectNone(offer);
    await typeIn(tester, ' app-2');
    expectOne(inside(offer, find.text('APP-2  Quotes are lost')));
    final word = editorOf(tester, 0).caretRect((para: 0, offset: 17))!;
    expect(tester.getTopLeft(offer).dx, word.left);
    await key(tester, .enter);
    expectNone(offer);
    final para = editorOf(tester, 0).model.paras.single;
    expect(para.text, 'We wait ISO-9001 APP-2 Quotes are lost');
    expect(
      para.marksAt(18)[BridgeMarkKind.link]?.url,
      'liquid://page/${kit.pageOf('t2')}',
    );
    await typeIn(tester, ' now');
    expect(para.marksAt(para.text.length - 1), isEmpty);

    await typeIn(tester, ' app 2');
    expectOne(offer);
    await key(tester, .enter);
    final paras = editorOf(tester, 0).model.paras;
    expect(paras.first.text, endsWith(' now app 2'));
    await typeIn(tester, 'APP-1');
    expectOne(offer);
    kit.core.deferReads(.idAtEnd);
    await typeIn(tester, '2');
    await key(tester, .enter);
    expect(paras[1].text, 'APP-12');
    kit.core.resumeReads();
    await tester.pumpAndSettle();
  });

  testWidgets('Esc leaves the ID as text, also while the number goes on', (
    tester,
  ) async {
    await show(tester);
    await typeIn(tester, ' APP-');
    await typeIn(tester, '2');
    expectOne(offer);
    await key(tester, .escape);
    expectNone(offer);
    await key(tester, .backspace);
    await typeIn(tester, '1');
    expectNone(offer);
    expect(editorOf(tester, 0).model.paras.single.text, 'We wait APP-1');
  });
}
