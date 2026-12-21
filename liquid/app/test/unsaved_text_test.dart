import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/calculation_block.dart';
import 'package:liquid/src/workspace/chart_block.dart';
import 'package:liquid/src/workspace/math_block.dart';
import 'package:liquid/src/workspace/table_block.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'page_kit.dart';

typedef _Writing = ({
  List<Part> parts,
  Future<void> Function(WidgetTester tester) open,
  Finder field,
  String Function() stored,
});

void main() {
  final kit = PageKit();

  Finder titleIn(Type block) => find
      .descendant(of: find.byType(block), matching: find.byType(TextField))
      .first;
  String textOf(int index) => kit.fake.texts[kit.blockAt(index)]!;
  String titleOf(int index) => kit.fake.views[kit.page]![index].title;
  Future<void> nothing(WidgetTester tester) async {}
  Future<void> openPage(WidgetTester tester, OpenPage open) async {
    kit.workspace.open.value = open;
    await tester.pumpAndSettle();
  }

  final code = find.byKey(const Key('code'));
  final writings = <String, _Writing>{
    'a Code Block': (
      parts: const [CodePart('x')],
      open: nothing,
      field: code,
      stored: () => textOf(0),
    ),
    'a Math Block': (
      parts: const [TextPart('x')],
      open: (tester) async {
        await kit.workspace.apply(
          mutation(
            BridgeMutationKind.turnIntoMath,
            page: kit.page,
            view: kit.fake.views[kit.page]!.first.id,
          ),
        );
        await tester.pumpAndSettle();
        await tester.tap(find.byType(MathBlock));
        await tester.pumpAndSettle();
      },
      field: find.byKey(const Key('math source')),
      stored: () => textOf(0),
    ),
    'a Table View title': (
      parts: const [TablePart([])],
      open: nothing,
      field: titleIn(TableBlock),
      stored: () => titleOf(0),
    ),
    'a Chart title': (
      parts: const [
        ChartPart(
          BridgeChartSetup(
            kind: BridgeChartKind.bar,
            value: BridgeChartValue.count,
          ),
          [],
        ),
      ],
      open: nothing,
      field: titleIn(ChartBlock),
      stored: () => titleOf(0),
    ),
    'a Calculation title': (
      parts: const [CalculationPart([])],
      open: nothing,
      field: titleIn(CalculationBlock),
      stored: () => titleOf(0),
    ),
    'a Page title': (
      parts: const [TextPart('x')],
      open: nothing,
      field: find.byKey(const Key('page-title')),
      stored: () => kit.fake.pages.values.first
          .firstWhere((page) => page.id == kit.page)
          .title,
    ),
    'a Table name': (
      parts: const [TablePart([])],
      open: (tester) =>
          openPage(tester, OpenPage.table(kit.fake.tables.single.id)),
      field: find.byKey(const Key('table page name')),
      stored: () => kit.fake.tables.single.name,
    ),
    'a Source name': (
      parts: const [TextPart('x')],
      open: (tester) async {
        final area = kit.fake.areas.single.id;
        final source = await kit.fake.addSource(area: area, path: '/docs');
        await openPage(tester, OpenPage.source(area, source));
      },
      field: find.byKey(const Key('source name')),
      stored: () => kit.fake.sourceList.values.first.single.name,
    ),
    'the Workspace name': (
      parts: const [TextPart('x')],
      open: (tester) async {
        await tester.tap(find.byKey(const Key('current workspace')));
        await tester.pumpAndSettle();
      },
      field: find.byKey(const Key('workspace name')),
      stored: () => kit.fake.name,
    ),
    'the Workspace name in Settings': (
      parts: const [TextPart('x')],
      open: (tester) async {
        await tester.tap(find.byTooltip('Settings'));
        await tester.pumpAndSettle();
        await tester.tap(
          find.descendant(
            of: find.byKey(const Key('settings')),
            matching: find.text('General'),
          ),
        );
        await tester.pumpAndSettle();
      },
      field: find.byKey(const Key('settings workspace name')),
      stored: () => kit.fake.name,
    ),
  };

  Future<void> compose(WidgetTester tester, _Writing writing) async {
    await kit.show(tester, writing.parts);
    await writing.open(tester);
    await tester.tap(writing.field);
    await tester.pump();
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'にほん',
        selection: TextSelection.collapsed(offset: 3),
        composing: TextRange(start: 0, end: 3),
      ),
    );
    await tester.pump();
    expect(writing.stored(), isNot('にほん'), reason: 'still composed');
  }

  for (final MapEntry(key: what, value: writing) in writings.entries) {
    testWidgets('text still composed in $what is kept when it closes, loses '
        'focus or the app quits', (tester) async {
      final leaving = <String, Future<void> Function()>{
        'it closes': () => tester.pumpWidget(const SizedBox()),
        'it loses focus': () async =>
            FocusManager.instance.primaryFocus!.unfocus(),
        'the app quits': () async => kit.workspace.drain(),
      };
      for (final MapEntry(key: how, value: leave) in leaving.entries) {
        await compose(tester, writing);
        await leave();
        await tester.pumpAndSettle();
        expect(writing.stored(), 'にほん', reason: how);
        await tester.pumpWidget(const SizedBox());
        await tester.pumpAndSettle();
      }
    });
  }

  Future<void> typeCode(WidgetTester tester, String text) async {
    await tester.enterText(code, text);
    await tester.pump();
  }

  String shownCode(WidgetTester tester) =>
      tester.widget<TextField>(code).controller!.text;

  testWidgets('a read from before the last keystroke does not undo it', (
    tester,
  ) async {
    await kit.show(tester, const [CodePart('x')]);
    kit.fake.deferReads(BridgeQueryKind.code);
    kit.fake.announce(
      BridgeResource(
        kind: BridgeResourceKind.block,
        page: kit.page,
        block: kit.blockAt(0),
      ),
    );
    await tester.pump();
    expect(kit.fake.deferred, isNotEmpty);
    kit.fake.gate = Completer();
    await typeCode(tester, 'xy');
    kit.fake.resumeReads();
    await tester.pumpAndSettle();
    expect(shownCode(tester), 'xy');
    kit.fake.gate!.complete();
    await tester.pumpAndSettle();
    expect(shownCode(tester), 'xy');
    expect(textOf(0), 'xy');
  });

  testWidgets('text the Workspace refused is not shown as kept', (
    tester,
  ) async {
    await kit.show(tester, const [CodePart('x')]);
    kit.fake.refuseNext = 1;
    await typeCode(tester, 'xy');
    await tester.pumpAndSettle();
    expect((shownCode(tester), textOf(0)), ('x', 'x'));
    await typeCode(tester, 'xz');
    await tester.pumpAndSettle();
    expect((shownCode(tester), textOf(0)), ('xz', 'xz'));
  });

  testWidgets('a rename elsewhere leaves a title being composed alone', (
    tester,
  ) async {
    final chart = writings['a Chart title']!;
    await compose(tester, chart);
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.renameView,
        page: kit.page,
        view: kit.fake.views[kit.page]!.first.id,
        text: 'Elsewhere',
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(chart.field).controller!.text, 'にほん');
    FocusManager.instance.primaryFocus!.unfocus();
    await tester.pumpAndSettle();
    expect(chart.stored(), 'にほん');
  });
}
