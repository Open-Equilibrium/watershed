import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/workspace/formula_field.dart';
import 'package:liquid/src/workspace/table_block.dart';
import 'package:liquid/src/workspace/whiteboard_block.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit(statusBar: true);

  Future<void> show(WidgetTester tester, List<String> texts) =>
      kit.show(tester, [for (final text in texts) TextPart(text)]);

  Future<void> setText(
    WidgetTester tester,
    String text, {
    bool composing = false,
  }) async {
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: text.length),
        composing: composing
            ? TextRange(start: 0, end: text.length)
            : TextRange.empty,
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> type(WidgetTester tester, int index, String typed) async {
    final model = editorOf(tester, index).model;
    await place(tester, index, model.end(model.paras.length - 1));
    await typeIn(tester, typed);
  }

  Future<void> addTable(WidgetTester tester, int index) async {
    await type(tester, index, '/');
    await type(tester, index, 'table');
    await key(tester, LogicalKeyboardKey.enter);
    await key(tester, LogicalKeyboardKey.enter);
  }

  final menu = find.byKey(const Key('slash commands'));
  Finder item(String label) => find.descendant(
    of: menu,
    matching: find.byKey(ValueKey('choice $label')),
  );

  Finder inTable(Finder matching) =>
      find.descendant(of: find.byType(TableBlock), matching: matching);

  BridgeView viewAt(int index) => kit.fake.views[kit.page]![index];

  String databaseName(int index) =>
      kit.fake.databases[viewAt(index).block]!.name;

  int renames() => kit.fake.applied
      .where((applied) => applied.kind == BridgeMutationKind.renameView)
      .length;

  Future<void> rename(WidgetTester tester, String title) async {
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.renameView,
        page: kit.page,
        view: viewAt(0).id,
        text: title,
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('a View\'s title follows a rename elsewhere, focused or not', (
    tester,
  ) async {
    await show(tester, ['']);
    await addTable(tester, 0);
    await rename(tester, 'Trips');
    await tester.tap(section(0));
    await tester.pumpAndSettle();
    expect(inTable(find.text('Trips')), findsOneWidget);
    await rename(tester, 'Hotels');
    expect(inTable(find.text('Hotels')), findsOneWidget);
  });

  testWidgets('a Table\'s name is written once a composition ends', (
    tester,
  ) async {
    await show(tester, ['']);
    await addTable(tester, 0);
    for (final typed in ['n', 'ni', 'nih']) {
      await setText(tester, typed, composing: true);
    }
    expect(renames(), 0);
    await setText(tester, '你好');
    expect(renames(), 1);
    expect(databaseName(0), '你好');
  });

  testWidgets('Draw on a blank Page starts a Whiteboard with the pen', (
    tester,
  ) async {
    await show(tester, []);
    await tester.tap(section(0));
    await tester.pump();
    await typeIn(tester, '/');
    await typeIn(tester, 'dr');
    expect(item('Draw'), findsOneWidget);
    expect(item('Whiteboard'), findsNothing);
    await key(tester, LogicalKeyboardKey.enter);
    expect(
      kit.fake.views[kit.page]!.map((view) => view.kind),
      [BridgeBlockKind.whiteboard, BridgeBlockKind.section],
      reason: 'the line below stays for typing, as other slash Blocks leave it',
    );
    expect(boardTools.tool, BoardTool.pen);
  });

  testWidgets('/calc offers the Calculation Block and the inline calculation', (
    tester,
  ) async {
    await show(tester, ['']);
    await tester.tap(section(0));
    await tester.pump();
    await typeIn(tester, '/');
    await typeIn(tester, 'calc');
    expect(item('Calculation'), findsOneWidget);
    expect(item('Inline calculation'), findsOneWidget);
  });

  testWidgets('the inline calculation opens a formula where the slash was', (
    tester,
  ) async {
    await show(tester, ['']);
    await tester.tap(section(0));
    await tester.pump();
    await typeIn(tester, '/');
    await typeIn(tester, 'inline');
    await key(tester, LogicalKeyboardKey.enter);
    expect(find.byType(FormulaField), findsOneWidget);
    expect(sectionText('/inline'), findsNothing);
  });

  testWidgets(
    'a Whiteboard from a slash command takes no focus after a person input',
    (tester) async {
      await show(tester, ['']);
      await tester.tap(section(0));
      await tester.pump();
      await typeIn(tester, '/');
      await typeIn(tester, 'whiteboard');
      kit.fake.gatedKinds = {BridgeMutationKind.addWhiteboardBlock};
      kit.fake.gate = Completer<void>();
      await key(tester, LogicalKeyboardKey.enter);
      kit.fake.gate!.complete();
      await tester.runAsync(() => Future<void>.delayed(Duration.zero));
      kit.workspace.personInput();
      await tester.pump();
      await tester.pump();
      expect(find.byType(DrawingFrame), findsOneWidget);
      expect(FocusManager.instance.primaryFocus?.debugLabel, isNot('Drawing'));
      kit.fake.gate = null;
      kit.fake.gatedKinds = null;
    },
  );

  testWidgets(
    'an inline calculation opens without focus when a person input lands before its references',
    (tester) async {
      await show(tester, ['']);
      await tester.tap(section(0));
      await tester.pump();
      await typeIn(tester, '/');
      await typeIn(tester, 'inline');
      kit.fake.deferredKinds = {BridgeQueryKind.tables};
      kit.fake.deferred = [];
      await key(tester, LogicalKeyboardKey.enter);
      await tester.runAsync(() => Future<void>.delayed(Duration.zero));
      expect(kit.fake.deferred, isNotEmpty);
      kit.workspace.personInput();
      for (final release in [...kit.fake.deferred!]) {
        release.complete();
      }
      kit.fake.deferredKinds = {};
      await tester.runAsync(() => Future<void>.delayed(Duration.zero));
      await tester.pump();
      await tester.pump();
      expect(find.byType(FormulaField), findsOneWidget);
      expect(
        FocusManager.instance.primaryFocus?.context
            ?.findAncestorWidgetOfExactType<FormulaField>(),
        isNull,
      );
    },
  );
}
