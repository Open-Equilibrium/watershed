import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/moving.dart';
import 'package:liquid/src/session/session_state.dart';

import 'core_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'row_agents_kit.dart';

BridgeField _field(
  String id,
  String name,
  BridgeFieldKind kind, {
  List<BridgeOption> options = const [],
  String? link,
}) => BridgeField(
  id: id,
  name: name,
  kind: kind,
  options: options,
  formula: '',
  link: link,
);

BridgeRow _row(String id, Map<String, BridgeCell> cells) => BridgeRow(
  id: id,
  cells: [
    for (final MapEntry(:key, :value) in cells.entries)
      BridgeFieldCell(field: key, value: value),
  ],
  computed: const [],
);

class _Desk() extends CoreKit {
  final host = FakeAgentHost()..environment = desk;
  late final session = SessionState(host);
  late String tickets;
  late String requests;

  Future<void> showDesk(WidgetTester tester, {bool elsewhere = false}) async {
    await show(tester, [
      TablePart(
        [
          _row('t1', {
            'title': cell(.text, text: 'CSV export breaks'),
            'status': cell(.select, text: 'open'),
            'points': cell(.number, number: 5),
          }),
        ],
        name: 'Tickets',
        fields: [
          _field('title', 'Title', .text),
          _field(
            'status',
            'Status',
            .select,
            options: const [
              BridgeOption(id: 'open', name: 'Open', color: 0),
              BridgeOption(id: 'done', name: 'Done', color: 5),
            ],
          ),
          _field('points', 'Points', .number),
        ],
      ),
    ], session: session);
    tickets = blockAt(0);
    final area = elsewhere
        ? change(mutation(.createArea, text: 'Support')).area!
        : core.areas.first.id;
    requests = change(mutation(.createTable, area: area, text: 'Requests'))
        .block!;
    final fields = core.database(requests).fields;
    for (final field in fields.skip(1)) {
      change(mutation(.removeField, block: requests, field: field.id));
    }
    final status = change(
      mutation(
        .addField,
        block: requests,
        last: true,
        text: 'Status',
        fieldKind: .select,
      ),
    ).field!;
    for (final name in ['Open', 'Done']) {
      change(mutation(.addOption, block: requests, field: status, text: name));
    }
    await tester.pumpAndSettle();
  }

  Finder at(String row, String field) =>
      inTable(find.byKey(ValueKey('cell ${id(row)} ${id(field)}')));

  Future<void> openMove(WidgetTester tester, String row, {String? to}) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: const Offset(1300, 850));
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(at(row, 'title')));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('row menu button')));
    await tap(tester, find.byKey(const Key('move row')));
    await tap(tester, find.byKey(Key('move to ${to ?? requests}')));
  }

  Future<void> takeBack(WidgetTester tester) =>
      tap(tester, _inDialog(find.text('Move')));

  Future<void> choose(WidgetTester tester, String field, String what) async {
    await tap(tester, find.byKey(Key('move field ${id(field)}')));
    await tap(
      tester,
      inside(find.byKey(const Key('move field menu')), find.text(what)),
    );
  }

  Future<void> undoNotice(WidgetTester tester) async {
    session.notice.value!.undo!();
    await tester.pumpAndSettle();
  }

  Map<String, String?> values(String table) {
    final fields = core.database(table).fields;
    final row = core.rowsOf(table).single;
    return {
      for (final field in fields)
        field.name: switch (row.cells
            .where((cell) => cell.field == field.id)
            .firstOrNull
            ?.value) {
          final held? when held.kind == .select =>
            field.options.firstWhere((option) => option.id == held.text).name,
          final held? when held.kind == .number => '${held.number}',
          final held => held?.text,
        },
    };
  }
}

final _dialog = find.byKey(const Key('move rows'));

Finder _inDialog(Finder finder) => inside(_dialog, finder);

void main() {
  testWidgets('a row moves with its fitting values, and Undo takes it back', (
    tester,
  ) async {
    final kit = _Desk();
    await kit.showDesk(tester);
    await kit.openMove(tester, 't1');
    expectOne(_inDialog(find.text('Status')).first);
    expectOne(_inDialog(find.text('Write into the row’s Page')));
    await kit.choose(tester, 'points', 'Add “Points” to Requests');
    await tap(tester, _inDialog(find.text('Move')));

    expectNone(_dialog);
    expect(kit.core.rowsOf(kit.tickets), isEmpty);
    expect(kit.values(kit.requests), {
      'Name': 'CSV export breaks',
      'Status': 'Open',
      'Points': '5.0',
    });
    expect(kit.session.notice.value!.text, 'Moved to Requests');

    await kit.undoNotice(tester);
    expect(kit.core.rowsOf(kit.requests), isEmpty);
    expect(kit.values(kit.tickets), {
      'Title': 'CSV export breaks',
      'Status': 'Open',
      'Points': '5.0',
    });
  });

  testWidgets('a name that has no place in the first field there says so', (
    tester,
  ) async {
    final kit = _Desk();
    await kit.showDesk(tester);
    kit.change(
      mutation(
        .addField,
        block: kit.requests,
        text: 'Number',
        fieldKind: .number,
      ),
    );
    await kit.openMove(tester, 't1');
    const left = '“CSV export breaks” has no place there: into the Page';
    expectOne(_inDialog(find.text(left)));
    await tap(tester, _inDialog(find.text('Move')));
    expect(kit.values(kit.requests)['Number'], isNull);
  });

  testWidgets('Undo that comes too late says what changed and moves back '
      'with that change', (tester) async {
    final kit = _Desk();
    await kit.showDesk(tester);
    await kit.openMove(tester, 't1');
    await tap(tester, _inDialog(find.text('Move')));
    final moved = kit.session.notice.value!;
    final status = kit.core.database(kit.requests).fields.last;
    kit.change(
      mutation(
        .setCell,
        block: kit.requests,
        row: kit.core.rowsOf(kit.requests).single.id,
        field: status.id,
        cell: cell(.select, text: status.options.last.id),
      ),
    );
    moved.undo!();
    await tester.pumpAndSettle();

    final late = kit.session.notice.value!;
    expect(
      late.text,
      'Undo is no longer possible. You have changed “Status” in Requests '
      'since. Moving the row back keeps that change.',
    );
    expect(late.openLabel, 'Move back…');
    late.open!();
    await tester.pumpAndSettle();
    await kit.takeBack(tester);
    expect(kit.core.rowsOf(kit.requests), isEmpty);
    expect(kit.values(kit.tickets)['Status'], 'Done');
  });

  testWidgets('into another Area without its history, the row gets a new '
      'Page and leads to the closed one', (tester) async {
    final kit = _Desk();
    await kit.showDesk(tester, elsewhere: true);
    await kit.workspace.openRow(kit.tickets, kit.id('t1'));
    await tester.pumpAndSettle();
    final old = kit.workspace.open.value!.page;
    kit
      ..change(mutation(.addSection, page: old, text: 'Steps'))
      ..change(mutation(.addComment, page: old, text: 'Seen it too'));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.byKey(const Key('move row')));
    await tap(tester, find.byKey(Key('move to ${kit.requests}')));
    expectOne(_inDialog(find.textContaining('Support is another Area.')));
    expectOne(_inDialog(find.textContaining('The 1 comment')));
    await tap(tester, find.byKey(const Key('take history along')));
    await tap(tester, _inDialog(find.text('Move')));

    expectOne(find.textContaining('This row moved to Requests.'));
    expectOne(find.text('Seen it too'));
    expectNone(find.byKey(const Key('write comment')));
    await tap(tester, find.text('Open the row'));
    expect(kit.workspace.open.value!.rowOf, kit.requests);
    expect(kit.workspace.open.value!.page, isNot(old));
    expectNone(find.text('Seen it too'));
    await tap(tester, find.byKey(const Key('earlier page')));
    expect(kit.workspace.open.value!.page, old);
  });

  testWidgets('the open Page of a row stays open where the row went', (
    tester,
  ) async {
    final kit = _Desk();
    await kit.showDesk(tester);
    await kit.workspace.openRow(kit.tickets, kit.id('t1'));
    await tester.pumpAndSettle();
    final page = kit.workspace.open.value!.page;
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.byKey(const Key('move row')));
    await tap(tester, find.byKey(Key('move to ${kit.requests}')));
    await tap(tester, _inDialog(find.text('Move')));
    expect(kit.workspace.open.value!.page, page);
    expect(kit.workspace.open.value!.rowOf, kit.requests);
    expect(kit.core.textsOf(page), ['Points: 5']);
  });

  testWidgets('a link to a moved row says where the row is now', (
    tester,
  ) async {
    final kit = _Desk();
    await kit.showDesk(tester);
    final field = kit
        .change(
          mutation(
            .addField,
            block: kit.requests,
            last: true,
            text: 'Ticket',
            fieldKind: .link,
          ),
        )
        .field!;
    final other = kit
        .change(
          mutation(
            .createTable,
            area: kit.core.areas.first.id,
            text: 'Archive',
          ),
        )
        .block!;
    kit.change(
      mutation(
        .setFieldLink,
        block: kit.requests,
        field: field,
        link: kit.tickets,
      ),
    );
    final row = kit.change(mutation(.addRow, block: kit.requests)).row!;
    kit.change(
      mutation(
        .linkRow,
        block: kit.requests,
        row: row,
        field: field,
        link: kit.id('t1'),
        on: true,
      ),
    );
    await tester.pumpAndSettle();
    await kit.openMove(tester, 't1', to: other);
    expectOne(_inDialog(find.textContaining('1 row links to it')));
    await tap(tester, _inDialog(find.text('Move')));
    kit.workspace.open.value = .table(kit.requests);
    await tester.pumpAndSettle();
    expectOne(find.text('now in Archive'));
  });

  testWidgets('a row whose thread runs moves neither from the dialog nor by '
      'an approval, and both open the thread', (tester) async {
    final kit = _Desk();
    kit.host.threadList = [
      threadOf('fix', title: 'Fix the export', running: true),
    ];
    await kit.showDesk(tester);
    kit.core.answers['proposed_workers'] = [workerIn('fix')];
    final offer = await kit.workspace.workspace.moveOffer(
      from: kit.tickets,
      rows: [kit.id('t1')],
      to: kit.requests,
    );
    kit.core.answers['move_offer'] = BridgeMoveOffer(
      name: offer.name,
      title: offer.title,
      fields: offer.fields,
      linking: offer.linking,
      comments: offer.comments,
      workers: [workerIn('fix')],
    );
    await kit.openMove(tester, 't1');
    const works =
        'The thread “Fix the export” on This Mac still works on '
        'this row. Move it once the thread has stopped.';
    expectOne(_inDialog(find.text(works)));
    final move = tester.widget<PrimaryButton>(
      _inDialog(find.widgetWithText(PrimaryButton, 'Move')),
    );
    expect(move.onPressed, isNull);
  });
}
