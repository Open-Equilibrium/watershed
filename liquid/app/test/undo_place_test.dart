import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/status_bar.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);
  late String area;
  late String table;

  Future<String> page(String title) async {
    final made = await kit.workspace.apply(
      mutation(.createPage, area: area, text: title),
    );
    return made.page!;
  }

  Future<BridgeApplied> pay(double amount) => kit.workspace.apply(
    mutation(
      .setCell,
      block: table,
      row: kit.id('r1'),
      field: kit.id('amount'),
      cell: cell(.number, number: amount),
    ),
  );

  Future<OpenPage?> after(
    WidgetTester tester,
    Future<void> Function() revise,
  ) async {
    await revise();
    await tester.pumpAndSettle();
    return kit.workspace.open.value;
  }

  Future<void> show(WidgetTester tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    area = kit.workspace.open.value!.area;
    table = kit.blockAt(0);
  }

  testWidgets(
    'a replacement notice cannot take a press or revive an old offer',
    (tester) async {
      final session = SessionState(null);
      await kit.show(tester, [TablePart(expenses)], session: session);
      final calls = <int>[];
      session.notify(
        .info,
        'Old',
        undo: () => calls.add(1),
        until: Completer<void>().future,
      );
      await tester.pump();
      final press = await tester.startGesture(
        tester.getCenter(find.byKey(const Key('status undo'))),
      );
      session.notify(.info, 'New offer', undo: () => calls.add(2));
      await tester.pump();
      await press.up();
      await tester.pump();
      expect(calls, isEmpty);
      expectOne(find.text('New offer'));
      await tester.pump(noticeFade);
      await tester.pump();
      expect(session.notice.value, isNull);
      expect(session.notices.value, hasLength(2));
    },
  );

  testWidgets('Undo and Redo stay where a changed cell shows and else open its '
      'row', (tester) async {
    await show(tester);
    final notes = await page('Notes');
    await pay(90);
    final (undo, redo) = (kit.workspace.undo, kit.workspace.redo);
    expect((await after(tester, undo))!.page, kit.page);
    expect((await after(tester, redo))!.page, kit.page);
    kit.workspace.open.value = OpenPage(area, notes);
    await tester.pumpAndSettle();
    final opened = await after(tester, undo);
    expect((opened!.table, opened.row), (table, kit.id('r1')));
    expect((await after(tester, redo))!.table, table);
  });

  testWidgets(
    'Undo of a deleted Page opens it in its Area, and Redo leaves the person '
    'where they are',
    (tester) async {
      await show(tester);
      final here = area;
      final made = await kit.workspace.apply(
        mutation(.createArea, text: 'Lisbon'),
      );
      area = made.area!;
      final notes = await page('Notes');
      await kit.workspace.apply(mutation(.deletePage, page: notes));
      await tester.pumpAndSettle();
      expect((await after(tester, kit.workspace.undo))!.page, notes);
      kit.workspace.open.value = OpenPage(here, kit.page);
      await tester.pumpAndSettle();
      expect((await after(tester, kit.workspace.redo))!.page, kit.page);
    },
  );

  testWidgets('Workspace restore yields to an edit or a change of place', (
    tester,
  ) async {
    final session = SessionState(null);
    await kit.show(tester, [TablePart(expenses)], session: session);
    final here = kit.workspace.open.value!;
    area = here.area;
    table = kit.blockAt(0);
    final other = await page('Other');
    for (final edit in [true, false]) {
      session.notify(
        .info,
        'Moved the Workspace to Trash',
        restoreWorkspace: true,
        undo: () => fail('Restored'),
      );
      await tester.pumpAndSettle();
      expectText('Undo Ctrl+Z');
      if (edit) {
        await pay(45);
      } else {
        kit.workspace.open.value = OpenPage(area, other);
      }
      await tester.pumpAndSettle();
      expectNone(find.text('Undo Ctrl+Z'));
      expectOne(keyed('status undo'));
      await chord(tester, .controlLeft, .keyZ);
    }
  }, variant: const TargetPlatformVariant({TargetPlatform.linux}));

  testWidgets('a notice about several changes goes once all are undone', (
    tester,
  ) async {
    await show(tester);
    final actions = [(await pay(90)).action, (await pay(91)).action];
    kit.workspace.tellRows((_) => '', rows: 1, left: 0, actions: actions);
    await tester.pumpAndSettle();
    await after(tester, kit.workspace.undo);
    expect(keyed('status undo'), findsOneWidget);
    await after(tester, kit.workspace.undo);
    expect(keyed('status undo'), findsNothing);
  });
}
