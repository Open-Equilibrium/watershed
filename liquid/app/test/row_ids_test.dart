import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'core_kit.dart';
import 'focus_kit.dart';
import 'mac_input.dart';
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
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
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

  testWidgets('a column of keys is offered and says what every row gets', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final kit = TicketKit();
    await kit.showTickets(tester);
    for (final (row, title) in [('t1', 'OLD-7'), ('t2', 'OLD-9')]) {
      kit.change(
        mutation(
          .setCell,
          block: kit.tickets,
          row: kit.id(row),
          field: kit.id('title'),
          cell: cell(.text, text: title),
        ),
      );
    }
    kit.addRows(kit.tickets, [
      for (final title in ['OLD-8', 'T2-4', 'Quotes'])
        BridgeRow(
          id: title,
          cells: [
            BridgeFieldCell(
              field: 'title',
              value: cell(.text, text: title),
            ),
          ],
          computed: const [],
        ),
    ]);
    await tester.pumpAndSettle();
    await choose(tester, ofTickets);
    expectOne(inside(panel, find.text('OLD-1, OLD-2, …')));
    final keys = inside(panel, find.byKey(const Key('id numbers')));
    Matcher choice({required bool on}) => isSemantics(
      label: 'Take the numbers from “Title”',
      hasToggledState: true,
      isToggled: on,
      isFocusable: true,
      hasTapAction: true,
    );
    expect(tester.getSemantics(keys), choice(on: false));
    expectNone(inside(panel, find.textContaining('New number')));

    await key(tester, .tab);
    await key(tester, .space);
    expect(tester.getSemantics(keys), choice(on: true));
    expectOne(
      inside(
        panel,
        find.textContaining(
          'Number from “Title”: 4 rows. New number after the highest: 1 row.',
        ),
      ),
    );
    await typeInto(tester, prefix, 't2');
    expectOne(inside(panel, find.text('T2-1, T2-2, …')));
    await tap(tester, inside(panel, find.text('Add ID')));
    final added = kit.applied(.addIdField).single;
    expect((added.prefix, added.field), ('T2', kit.id('title')));
    semantics.dispose();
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
  testWidgets('an ID is read-only and names its row beside the title', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester, numbered: true);
    kit.core.otherIds.addAll({
      kit.id('t1'): idCell('APP', 7, shared: true),
      kit.id('t2'): idCell('APP', 0),
    });
    kit.change(
      mutation(.renameDatabase, block: kit.tickets, text: 'Open tickets'),
    );
    await tester.pumpAndSettle();
    expectOne(find.byTooltip('Another row has this ID too'));
    expectOne(find.byTooltip('This row has no number yet'));

    final before = kit.core.applied.length;
    await tap(tester, kit.gridCell('t1', 'id'));
    await tap(tester, kit.gridCell('t1', 'id'));
    await tester.sendKeyEvent(.digit4, character: '4');
    await key(tester, .backspace);
    expect(kit.core.applied.length, before);

    await key(tester, .space);
    expect(kit.titleShown(tester), 'CSV export breaks');
    expectOne(find.text('APP-7'));
  });

  testWidgets('the column menu changes the prefix and nothing else about the '
      'type', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester, numbered: true);
    final header = find.ancestor(
      of: kit.inTable(find.text('ID')),
      matching: find.byType(Row),
    );
    await tap(
      tester,
      inside(header.first, find.byKey(const Key('column menu'))),
    );
    final menu = find.byKey(const Key('field menu'));
    await tap(tester, inside(menu, find.byKey(const Key('field kind'))));
    expectNone(inside(menu, find.byKey(const Key('kind text'))));
    await typeInto(
      tester,
      inside(menu, find.byKey(const Key('id prefix'))),
      'bug',
    );
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    final written = kit.applied(.setPrefix).single;
    expect((written.field, written.prefix), (kit.id('id'), 'BUG'));
  });

  testWidgets('a filter takes an ID as it is written', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester, numbered: true);
    await tap(tester, kit.inTable(find.byKey(const Key('table filter'))).first);
    await tap(tester, find.text('Add a filter'));
    await tap(tester, find.byKey(const Key('filter field')));
    await tap(
      tester,
      inside(find.byKey(const Key('table query menu')), find.text('ID')).last,
    );
    await typeInto(tester, find.byKey(const Key('filter value')), 'app-2');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    Iterable<BridgeMutation> written() => kit.applied(.setTabFilter);
    final filter = written().single.filters.single;
    expect((filter.matches, filter.value?.text), (BridgeMatch.is_, 'app-2'));
    expectOne(find.textContaining('ID is APP-2'));
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('filter value')))
          .controller!
          .text,
      'APP-2',
    );
    await key(tester, .enter);
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(written(), hasLength(1));

    await typeInto(tester, find.byKey(const Key('filter value')), 'LAW');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expectOne(find.textContaining('“LAW” is no ID of this Table.'));
    expectOne(find.textContaining('ID is APP-2'));
  });
}

void _finding() {
  final bar = find.byKey(const Key('command center'));

  testWidgets('search leads from an ID to its row, before anything else', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester, numbered: true);
    await chord(tester, .metaLeft, .keyK);
    await tester.enterText(inside(bar, find.byType(TextField)), 'app 2');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expectOne(inside(bar, find.text('APP-2  Quotes are lost')));
    await key(tester, .enter);
    expect(kit.titleShown(tester), 'Quotes are lost');
  });

  testWidgets('a link field finds a row by its number and shows its ID', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester, numbered: true);
    final blocks = kit
        .change(
          mutation(
            .addField,
            block: kit.epics,
            text: 'Blocks',
            fieldKind: .link,
            last: true,
          ),
        )
        .field;
    kit.change(
      mutation(
        .setFieldLink,
        block: kit.epics,
        field: blocks,
        link: kit.tickets,
      ),
    );
    await tester.pumpAndSettle();
    final held = find.byKey(ValueKey('cell ${kit.id('e1')} $blocks'));
    final first = find.byKey(ValueKey('link choice ${kit.id('t1')}'));
    await tap(tester, held);
    await tap(tester, held);
    expectOne(first);
    await typeInto(tester, find.byKey(const Key('link search')), '2');
    expectNone(first);
    expectOne(find.text('APP-2  Quotes are lost'));
    await key(tester, .enter);
    expect(kit.applied(.linkRow).single.link, kit.id('t2'));
    expectOne(inside(held, find.text('APP-2  Quotes are lost')));
  });
}

void _inTexts() {
  final offer = find.byKey(const Key('row offer'));

  Future<TicketKit> show(WidgetTester tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester, numbered: true, written: {'t1': 'We wait'});
    await kit.openRow(tester, kit.tickets, 't1');
    await place(tester, 0, (para: 0, offset: 7));
    return kit;
  }

  testWidgets(
    'an ID an input method composes is offered once it is confirmed',
    (tester) async {
      await show(tester);
      await typeIn(tester, ' ');
      final mac = macOf(tester)..hear();
      await mac.compose('app-2');
      await tester.pumpAndSettle();
      expectNone(offer);
      await mac.confirm();
      await tester.pumpAndSettle();
      expectOne(inside(offer, find.text('APP-2  Quotes are lost')));
      final word = editorOf(tester, 0).caretRect((para: 0, offset: 8))!;
      expect(tester.getTopLeft(offer).dx, word.left);
      await key(tester, .enter);
      expect(
        editorOf(tester, 0).model.paras.single.text,
        'We wait APP-2 Quotes are lost',
      );
    },
  );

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

  testWidgets('Enter goes on writing after an ID written without a hyphen, '
      'until an arrow key moves into the offer', (tester) async {
    List<String> texts() => [
      for (final para in editorOf(tester, 0).model.paras) para.text,
    ];
    final enters = inside(offer, find.text('⏎'));

    await show(tester);
    await typeIn(tester, ' app 2');
    expectOne(inside(offer, find.text('APP-2  Quotes are lost')));
    expectNone(enters);
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(offer));
    await tester.pumpAndSettle();
    expectNone(enters);
    await key(tester, .enter);
    expect(texts(), ['We wait app 2', '']);
    expectNone(offer);

    await typeIn(tester, 'app2');
    expectNone(enters);
    await key(tester, .arrowDown);
    expectOne(enters);
    await key(tester, .enter);
    expect(texts(), ['We wait app 2', 'APP-2 Quotes are lost']);
  });

  testWidgets('Enter links only the ID that stands at the caret now', (
    tester,
  ) async {
    final kit = await show(tester);
    await typeIn(tester, ' APP-1');
    expectOne(offer);
    kit.core.deferReads(.idAtEnd);
    final waiting = kit.core.deferred!;
    await typeIn(tester, '2');
    expect(waiting, isNotEmpty);
    await key(tester, .enter);
    final paras = editorOf(tester, 0).model.paras;
    expect([for (final para in paras) para.text], ['We wait APP-12', '']);
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expectNone(offer);
  });
}
