import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/editing/text_change.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/calculation_block.dart';
import 'package:liquid/src/workspace/chart_block.dart';
import 'package:liquid/src/workspace/math_block.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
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
    'a Section': (
      parts: const [TextPart('')],
      open: nothing,
      field: find.byType(SectionEditor),
      stored: () => textOf(0).substring(1),
    ),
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
            .turnIntoMath,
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
      parts: const [ChartPart(BridgeChartSetup(kind: .bar, value: .count), [])],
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
      open: (tester) => openPage(tester, .table(kit.fake.tables.single.id)),
      field: find.byKey(const Key('table page name')),
      stored: () => kit.fake.tables.single.name,
    ),
    'a Source name': (
      parts: const [TextPart('x')],
      open: (tester) async {
        final area = kit.fake.areas.single.id;
        final source = await kit.fake.addSource(area: area, path: '/docs');
        await openPage(tester, .source(area, source));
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
      find
          .descendant(of: field, matching: find.byType(LineField))
          .evaluate()
          .isEmpty
      ? tester.widget<TextField>(field).controller!.text
      : codeIn(tester, field).text;

  Future<void> composeText(
    WidgetTester tester,
    String text,
    int from, [
    int? to,
  ]) async {
    final end = to ?? text.length;
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: text,
        selection: .collapsed(offset: end),
        composing: TextRange(start: from, end: end),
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
        selection: .collapsed(offset: mine.length),
        composing: TextRange(start: 0, end: mine.length),
      );
      final shown = joined(from, whole, theirs).value;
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
          selection: .collapsed(offset: mine.length),
          composing: TextRange(start: 0, end: mine.length),
        ),
        theirs,
      ).value;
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
          selection: .collapsed(offset: 3),
          composing: TextRange(start: 0, end: 3),
        ),
        theirs,
      ).value;
      expect(shown.text, text);
      expect(shown.composing.textInside(shown.text), composed);
      expect(shown.selection.baseOffset, text.indexOf('+1') + 2);
    }
  });

  test('edits made elsewhere in several lines leave the caret and the text '
      'being composed in their own line', () {
    (String, int) split(String marked) =>
        (marked.replaceAll('|', ''), marked.indexOf('|'));
    for (final (before, theirs, after) in [
      ('aa\nb|b\ncc', 'aXa\nbb\ncYc', 'aXa\nb|b\ncYc'),
      ('aa\nb|b\ncc', 'aXa\nbZb\ncYc', 'aXa\nb|Zb\ncYc'),
      ('aa\n|bb\ncc', 'new\naa\nnew\nbb', 'new\naa\nnew\n|bb'),
      ('aa|\nbb', 'aa\nnew\nbbY', 'aa|\nnew\nbbY'),
      ('aa\nb|b\ncc', 'aa\ncc', 'aa\n|cc'),
      ('aa\nb|b', 'aXa', 'aXa|'),
      ('one\nabc|d', 'One\nab\ncd', 'One\nab\nc|d'),
      ('one\nab\nc|d', 'One\nabcd', 'One\nabc|d'),
      ('a|', '', '|'),
    ]) {
      final (from, caret) = split(before);
      final (text, placed) = split(after);
      expect(text, theirs);
      final still = joined(
        from,
        TextEditingValue(
          text: from,
          selection: .collapsed(offset: caret),
        ),
        theirs,
      ).value;
      expect(still.text, theirs, reason: before);
      expect(still.selection.baseOffset, placed, reason: before);
      final composing = joined(
        from,
        TextEditingValue(
          text: from.replaceRange(caret, caret, '日本'),
          selection: .collapsed(offset: caret + 2),
          composing: TextRange(start: caret, end: caret + 2),
        ),
        theirs,
      ).value;
      expect(composing.text, after.replaceAll('|', '日本'), reason: before);
      expect(composing.composing.textInside(composing.text), '日本');
      expect(composing.selection.baseOffset, placed + 2, reason: before);
    }
  });

  testWidgets('edits elsewhere in two lines leave the caret of a Code Block '
      'and what it composes in their line', (tester) async {
    await kit.show(tester, const [CodePart('aa\nbb\ncc')]);
    await tester.tap(code);
    await tester.pump();
    final field = codeIn(tester, code);
    Future<void> elsewhere(String from, String to) async {
      await kit.workspace.apply(textEdit(kit.page, kit.blockAt(0), from, to));
      await tester.pumpAndSettle();
    }

    field.selection = const .collapsed(offset: 4);
    await elsewhere('aa\nbb\ncc', 'aXa\nbb\ncYc');
    expect(codeIn(tester, code).selection.baseOffset, 5);
    await composeText(tester, 'aXa\nb日b\ncYc', 5, 6);
    await elsewhere('aXa\nbb\ncYc', 'aXXa\nbb\ncYYc');
    expect(codeIn(tester, code).text, 'aXXa\nb日b\ncYYc');
    FocusManager.instance.primaryFocus!.unfocus();
    await tester.pumpAndSettle();
    expect(textOf(0), 'aXXa\nb日b\ncYYc');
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
    await enterCode(tester, code, text);
  }

  String shownCode(WidgetTester tester) => shown(tester, code);

  testWidgets('a read from before the last keystroke does not undo it', (
    tester,
  ) async {
    await kit.show(tester, const [CodePart('x')]);
    kit.fake.deferReads(.code);
    kit.fake.announce(
      BridgeResource(kind: .block, page: kit.page, block: kit.blockAt(0)),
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
        .renameView,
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
