import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/status_bar.dart';
import 'package:liquid/src/workspace/section/section_model.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);

  Finder mark(String kind, String id) =>
      find.byKey(ValueKey('review $kind $id'));

  String message(WidgetTester tester, Finder finder) =>
      tester.widget<Tooltip>(finder).message!;

  String field(String name) => kit.core
      .database(kit.core.tables.single.id)
      .fields
      .firstWhere((field) => field.name == name)
      .id;

  Iterable<String> fields() => kit.core
      .database(kit.core.tables.single.id)
      .fields
      .map((field) => field.name);

  Future<void> show(WidgetTester tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    kit.core.allowAgent();
  }

  void agent(String command, Map<String, Object?> args) =>
      kit.core.agent(command, {'table': kit.core.tables.single.id, ...args});

  void fill(String field, int row) => kit.change(
    mutation(
      .setCell,
      block: kit.core.tables.single.id,
      row: kit.id(expenses[row].id),
      field: field,
      cell: cell(.number, number: 3),
    ),
  );

  testWidgets('a new and a renamed field are marked on their name, a new '
      'option in the options of its field', (tester) async {
    await show(tester);
    agent('field add', {'name': 'Effort', 'kind': 'number'});
    agent('field set', {'field': 'Amount', 'name': 'Cost'});
    agent('option add', {'field': 'Category', 'name': 'Travel'});
    await tester.pumpAndSettle();
    final [added, renamed] = [
      for (final name in ['Effort', 'Cost']) mark('field', field(name)),
    ];
    expect(message(tester, added), startsWith('Added by Tide · Today'));
    expect(
      message(tester, renamed),
      startsWith('Renamed from Amount by Tide · Today'),
    );
    expect(mark('field', field('Category')), findsNothing);
  });

  testWidgets('Revert names what a person put into an added field and stays '
      'until its Undo there brings it back', (tester) async {
    await show(tester);
    agent('field add', {'name': 'Stage', 'kind': 'number'});
    await tester.pumpAndSettle();
    final stage = field('Stage');
    fill(stage, 0);
    final shown = kit.views.firstWhere((view) => view.kind == .database);
    kit.change(
      mutation(
        .setTabGroup,
        page: kit.page,
        view: shown.id,
        tab: shown.tabs.first.id,
        field: stage,
      ),
    );
    await tester.pumpAndSettle();
    final told = find.textContaining('Reverted. Gone with it: Set “Stage” ');
    await tap(tester, find.byKey(const Key('review revert')));
    expect(mark('field', stage), findsNothing);
    expectOne(told);
    kit.workspace.inform('Copied.');
    await tester.pumpAndSettle();
    expect(told, findsNothing);
    await tester.pump(noticeFade);
    await tester.pump(noticeFade);
    expectOne(told);
    await tap(tester, find.byKey(const Key('status undo')));
    expect(told, findsNothing);
    expect(mark('field', stage), findsOneWidget);
    expect(fields(), contains('Stage'));

    await tap(tester, find.byKey(const Key('review revert')));
    await tap(tester, told);
    await tester.pump(noticeFade);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('status undo')), findsNothing);
    await tap(tester, find.text('Undo'));
    expect(told, findsNothing);
    expect(fields(), contains('Stage'));

    await tap(tester, find.byKey(const Key('review revert')));
    expect(fields(), isNot(contains('Stage')));
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expect(told, findsNothing);
    expect(fields(), contains('Stage'));
  });

  testWidgets('the notice of a Revert goes only when that Revert is undone, '
      'and comes back with it', (tester) async {
    await kit.show(tester, [const TextPart('Hello'), TablePart(expenses)]);
    kit.core.allowAgent();
    final told = find.textContaining('Reverted.');
    String text(WidgetTester tester) => tester.widget<Text>(told).data!;
    Future<void> undo({bool redo = false}) async {
      await (redo ? kit.workspace.redo() : kit.workspace.undo());
      await tester.pumpAndSettle();
    }

    Future<void> revert(String name) async {
      agent('field add', {'name': name, 'kind': 'number'});
      await tester.pumpAndSettle();
      if (name == 'Stage') fill(field(name), 0);
      await tester.pumpAndSettle();
      await tap(tester, find.byKey(const Key('review revert')));
    }

    final first = kit.core.addSource('bank.csv');
    final second = kit.core.addSource('notes.md');
    await revert('Stage');
    expect(text(tester), contains('Gone with it: Set “Stage”'));
    await revert('Other');
    expect(text(tester), 'Reverted.');

    await kit.workspace.moveSource(first, after: second);
    await undo();
    expect(text(tester), 'Reverted.');
    for (var at = 0; at < 4; at++) {
      await kit.workspace.apply(
        mutation(
          .editSection,
          page: kit.page,
          block: kit.blockAt(0),
          edits: [edit(.splice, at: 5 + at, end: 5 + at, text: 'x')],
        ),
      );
    }
    await undo();
    expect(text(tester), 'Reverted.');

    await undo();
    expect(fields(), contains('Other'));
    expect(text(tester), contains('Gone with it: Set “Stage”'));
    await undo();
    expect(fields(), containsAll(['Stage', 'Other']));
    expect(told, findsNothing);

    await undo(redo: true);
    expect(fields(), isNot(contains('Stage')));
    expect(text(tester), contains('Gone with it: Set “Stage”'));
    await tap(tester, find.byKey(const Key('status undo')));
    expect(fields(), contains('Stage'));
    expect(told, findsNothing);
    await undo();
    expect(fields(), isNot(contains('Stage')));
    expectOne(told);

    await revert('Third');
    expect(text(tester), 'Reverted.');
    await tap(tester, told);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump(noticeFade);
    await tester.pump();
    expect(text(tester), contains('Gone with it: Set “Stage”'));
  });
}
