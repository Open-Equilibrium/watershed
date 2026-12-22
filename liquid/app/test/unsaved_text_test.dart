import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/text_change.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/calculation_block.dart';
import 'package:liquid/src/workspace/chart_block.dart';
import 'package:liquid/src/workspace/math_block.dart';
import 'package:liquid/src/workspace/table_block.dart';
import 'package:liquid/src/workspace/text_edit.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

typedef _Writing = ({
  List<Part> parts,
  Future<void> Function(WidgetTester tester) open,
  Finder field,
  String Function() stored,
});

void main() {
  test('a change never splits a character in two', () {
    expect(changeBetween('a😀b', 'a😁b'), (
      start: 1,
      removed: '😀',
      inserted: '😁',
    ));
    expect(changeBetween('a😀b', 'a🨀b'), (
      start: 1,
      removed: '😀',
      inserted: '🨀',
    ));
    expect(changeBetween('aa', 'aaa').start, 2);
    expect(changeBetween('aa', 'aaa', 1).start, 0);
  });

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
        await tap(tester, find.byType(MathBlock));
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
        await tap(tester, find.byKey(const Key('current workspace')));
      },
      field: find.byKey(const Key('workspace name')),
      stored: () => kit.fake.name,
    ),
    'the Workspace name in Settings': (
      parts: const [TextPart('x')],
      open: (tester) async {
        await tap(tester, find.byTooltip('Settings'));
        await tap(
          tester,
          inside(find.byKey(const Key('settings')), find.text('General')),
        );
      },
      field: find.byKey(const Key('settings workspace name')),
      stored: () => kit.fake.name,
    ),
  };

  String shown(WidgetTester tester, Finder field) =>
      tester.widget<TextField>(field).controller!.text;

  Future<void> composeText(WidgetTester tester, String text, int from) async {
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: text.length),
        composing: TextRange(start: from, end: text.length),
      ),
    );
    await tester.pump();
  }

  Future<void> compose(
    WidgetTester tester,
    _Writing writing, {
    String text = 'にほん',
    int from = 0,
  }) async {
    await kit.show(tester, writing.parts);
    await writing.open(tester);
    await tester.tap(writing.field);
    await tester.pump();
    await composeText(tester, text, from);
    expect(writing.stored(), isNot(text), reason: 'still composed');
  }

  Map<String, Future<void> Function()> leavings(WidgetTester tester) => {
    'it closes': () => tester.pumpWidget(const SizedBox()),
    'it loses focus': () async => FocusManager.instance.primaryFocus!.unfocus(),
    'the app quits': () async => kit.workspace.drain(),
  };

  test('two edits of one text are joined and neither is dropped', () {
    for (final (from, mine, theirs, both) in [
      ('x', 'x+1', 'ax', 'ax+1'),
      ('x', 'x+1', 'xb', 'x+1b'),
      ('abc', 'aXc', 'abcd', 'aXcd'),
      ('abc', 'aXc', 'ac', 'aXc'),
      ('abc', 'aXc', 'aYc', 'aXYc'),
      ('abcd', 'aXd', 'abYd', 'aXYd'),
      ('abcd', 'abXd', 'aYd', 'aYXd'),
      ('abc', 'ac', 'abYc', 'aYc'),
      ('abc', 'abXc', '', 'X'),
      ('abc', 'abc', 'aYc', 'aYc'),
      ('abc', 'abXc', 'abXc', 'abXc'),
    ]) {
      final whole = TextEditingValue(
        text: mine,
        selection: TextSelection.collapsed(offset: mine.length),
        composing: TextRange(start: 0, end: mine.length),
      );
      final shown = joined(from, whole, theirs);
      final reason = '$from: $mine and $theirs';
      expect(shown.text, both, reason: reason);
      expect(shown.selection.isValid, isTrue, reason: reason);
      expect(shown.selection.end, lessThanOrEqualTo(both.length));
      expect(shown.composing.end, lessThanOrEqualTo(both.length));
      expect(shown.composing.start, greaterThanOrEqualTo(0), reason: reason);
    }
  });

  test('joined edits keep an accent on its own letter', () {
    for (final (from, mine, theirs, both) in [
      ('x', 'xy', 'x\u0301', 'x\u0301y'),
      ('e', 'e\u0301', 'a', 'e\u0301a'),
      ('xz', 'x\u0301z', 'xyz', 'x\u0301yz'),
    ]) {
      final shown = joined(
        from,
        TextEditingValue(
          text: mine,
          selection: TextSelection.collapsed(offset: mine.length),
          composing: TextRange(start: 0, end: mine.length),
        ),
        theirs,
      );
      expect(shown.text, both);
      for (final at in [
        shown.selection.baseOffset,
        shown.composing.start,
        shown.composing.end,
      ]) {
        final before = both.substring(0, at).characters;
        final after = both.substring(at).characters;
        expect(before + after, both.characters, reason: '$both at $at');
      }
    }
  });

  test('a joined edit elsewhere stays out of the text being composed', () {
    for (final (theirs, text, composed) in [
      ('ax', 'ax+1', 'x+1'),
      ('xb', 'x+1b', 'x+1'),
    ]) {
      final shown = joined(
        'x',
        const TextEditingValue(
          text: 'x+1',
          selection: TextSelection.collapsed(offset: 3),
          composing: TextRange(start: 0, end: 3),
        ),
        theirs,
      );
      expect(shown.text, text);
      expect(shown.composing.textInside(shown.text), composed);
      expect(shown.selection.baseOffset, text.indexOf('+1') + 2);
    }
  });

  for (final what in ['a Code Block', 'a Math Block']) {
    testWidgets('text composed in $what joins an edit made elsewhere', (
      tester,
    ) async {
      final writing = writings[what]!;
      for (final MapEntry(key: how, value: leave) in leavings(tester).entries) {
        await compose(tester, writing, text: 'x+1', from: 1);
        await kit.workspace.apply(
          textEdit(kit.page, kit.blockAt(0), 'x', 'ax'),
        );
        await tester.pumpAndSettle();
        expect(shown(tester, writing.field), 'ax+1', reason: how);
        await leave();
        await tester.pumpAndSettle();
        await tester.pumpWidget(const SizedBox());
        await tester.pumpAndSettle();
        expect(textOf(0), 'ax+1', reason: how);
      }
    });
  }

  for (final MapEntry(key: what, value: writing) in writings.entries) {
    testWidgets('text still composed in $what is kept when it closes, loses '
        'focus or the app quits', (tester) async {
      for (final MapEntry(key: how, value: leave) in leavings(tester).entries) {
        await compose(tester, writing);
        await leave();
        await tester.pumpAndSettle();
        expect(writing.stored(), 'にほん', reason: how);
        if (how == 'the app quits') {
          expect(shown(tester, writing.field), 'にほん', reason: how);
        }
        await tester.pumpWidget(const SizedBox());
        await tester.pumpAndSettle();
        expect(writing.stored(), 'にほん', reason: '$how, then closes');
      }
    });
  }

  Future<void> typeCode(WidgetTester tester, String text) async {
    await tester.enterText(code, text);
    await tester.pump();
  }

  String shownCode(WidgetTester tester) => shown(tester, code);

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

  testWidgets('a refused title is taken back unless newer text replaced it', (
    tester,
  ) async {
    final chart = writings['a Chart title']!;
    await compose(tester, chart);
    kit.fake.gate = Completer();
    kit.fake.refuseNext = 1;
    await typeInto(tester, chart.field, 'draft');
    await composeText(tester, 'draft+1', 5);
    kit.fake.gate!.complete();
    await tester.pumpAndSettle();
    expect(shown(tester, chart.field), 'draft+1');
    FocusManager.instance.primaryFocus!.unfocus();
    await tester.pumpAndSettle();
    expect(chart.stored(), 'draft+1');

    kit.fake.refuseNext = 1;
    await typeInto(tester, chart.field, 'refused');
    expect(shown(tester, chart.field), 'draft+1');
  });

  testWidgets('a refused title typed again is sent again', (tester) async {
    final chart = writings['a Chart title']!;
    await compose(tester, chart);
    kit.fake.gate = Completer();
    kit.fake.refuseNext = 1;
    await typeInto(tester, chart.field, 'draft');
    await composeText(tester, 'draft+1', 5);
    kit.fake.gate!.complete();
    await tester.pumpAndSettle();
    await typeInto(tester, chart.field, 'draft');
    expect((shown(tester, chart.field), chart.stored()), ('draft', 'draft'));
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
    expect(shown(tester, chart.field), 'にほん');
    FocusManager.instance.primaryFocus!.unfocus();
    await tester.pumpAndSettle();
    expect(chart.stored(), 'にほん');
  });
}
