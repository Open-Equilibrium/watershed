import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/editing/text_change.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/workspace/calculation_block.dart';
import 'package:liquid/src/workspace/chart_block.dart';
import 'package:liquid/src/workspace/math_block.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/table_block.dart';
import 'package:liquid/src/workspace/text_edit.dart';
import 'package:liquid/src/workspace/workspace_general.dart' show renamePage;
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

typedef _Writing = ({
  List<Part> parts,
  Future<void> Function(WidgetTester tester) open,
  Finder field,
  String Function() stored,
});

void main() {
  final kit = CoreKit();

  Finder titleIn(Type block) =>
      inside(find.byType(block), find.byType(TextField)).first;
  String textOf(int index) => kit.codeText(kit.blockAt(index));
  String titleOf(int index) => kit.views[index].title;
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
      stored: () => kit.texts.single,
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
          mutation(.turnIntoMath, page: kit.page, view: kit.views.first.id),
        );
        await tester.pumpAndSettle();
        await tap(tester, find.byType(MathBlock));
      },
      field: find.byKey(const Key('math source')),
      stored: () => kit.mathText(kit.blockAt(0)),
    ),
    'a Table View title': (
      parts: const [TablePart([])],
      open: nothing,
      field: titleIn(TableBlock),
      stored: () => titleOf(0),
    ),
    'a Chart title': (
      parts: const [ChartPart(BridgeChartSetup(kind: .bar, value: .count))],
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
      stored: () => kit.pages.firstWhere((page) => page.id == kit.page).title,
    ),
    'a Table name': (
      parts: const [TablePart([])],
      open: (tester) => openPage(tester, .table(kit.core.tables.single.id)),
      field: find.byKey(const Key('table page name')),
      stored: () => kit.core.tables.single.name,
    ),
    'a Source name': (
      parts: const [TextPart('x')],
      open: (tester) async {
        final area = kit.core.areas.single.id;
        await openPage(tester, .source(area, kit.core.addSource('docs')));
      },
      field: find.byKey(const Key('source name')),
      stored: () => kit.core.sourcesOf(kit.core.areas.single.id).single.name,
    ),
    'the Workspace name': (
      parts: const [TextPart('x')],
      open: (tester) async {
        await tap(tester, find.byKey(const Key('current workspace')));
      },
      field: find.byKey(const Key('workspace name')),
      stored: () => kit.core.name,
    ),
    'the Workspace name in Settings': (
      parts: const [TextPart('x')],
      open: (tester) async {
        await tap(tester, find.byTooltip('Settings'));
        await tap(tester, inside(keyed('settings'), find.text('General')));
      },
      field: find.byKey(const Key('settings workspace name')),
      stored: () => kit.core.name,
    ),
    'an Automation name': (
      parts: const [TextPart('x')],
      open: (tester) async {
        await tap(tester, find.byKey(const Key('sidebar automations')));
        await tap(tester, find.text('New Automation'));
        await tap(tester, find.text('A row changes'));
      },
      field: find.byKey(const Key('automation name')),
      stored: () => kit.core.ask(.automations).automations.last.setup.name,
    ),
    'a tab name': (
      parts: const [TablePart([])],
      open: (tester) async {
        await tap(tester, inside(find.byType(TableBlock), find.text('Table')));
        await tap(tester, find.text('Rename'));
      },
      field: find.byKey(const Key('tab name')),
      stored: () => kit.views.single.tabs.single.name,
    ),
    'an area name': (
      parts: const [TextPart('x')],
      open: (tester) async {
        final name = kit.core.areas.single.name;
        await tester.tap(find.byKey(Key('name $name')));
        await tester.pump(kDoubleTapTimeout);
        await key(tester, .f2);
      },
      field: find.byKey(const Key('area name')),
      stored: () => kit.core.areas.single.name,
    ),
    'a Role name': (
      parts: const [TextPart('x')],
      open: (tester) async {
        await tap(tester, find.byTooltip('Settings'));
        await tap(tester, find.text('Roles'));
        await tap(tester, find.text('New Role'));
      },
      field: find.byKey(const Key('role name')),
      stored: () => kit.core.ask(.roles).roles.last.setup.name,
    ),
  };

  for (final name in [
    'a Table name',
    'a Table View title',
    'a Source name',
    'the Workspace name',
    'a Page title',
  ]) {
    testWidgets('one Undo restores $name after typing', (tester) async {
      final writing = writings[name]!;
      await kit.show(tester, writing.parts);
      await writing.open(tester);
      final before = writing.stored();
      final count = kit.core.entries().length;
      for (final text in ['N', 'Ne', 'New']) {
        await tester.enterText(writing.field, text);
        await tester.pumpAndSettle();
      }
      FocusManager.instance.primaryFocus!.unfocus();
      await tester.pumpAndSettle();
      expect(writing.stored(), 'New');
      expect(kit.core.entries(), hasLength(count + 1));
      await kit.workspace.undo();
      await tester.pumpAndSettle();
      expect(writing.stored(), before);
    });
  }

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
    await tapAndPump(tester, writing.field);
    await composeText(tester, text, from);
    expect(writing.stored(), isNot(text), reason: 'still composed');
  }

  Map<String, Future<void> Function()> leavings(WidgetTester tester) => {
    'it closes': () => tester.pumpWidget(const SizedBox()),
    'it loses focus': () async => FocusManager.instance.primaryFocus!.unfocus(),
    'the app quits': () async => kit.workspace.drain(),
  };

  test('two edits of one text are joined and neither is dropped', () {
    expect(changeBetween('a😀b', 'a🨀b').removed, '😀');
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
      ('x', 'xy', 'x\u0301', 'x\u0301y'),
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
      if (mine == 'x+1') {
        expect(shown.composing.textInside(both), mine, reason: reason);
      }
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

  testWidgets('an edit elsewhere moves the caret of a Code Block with it', (
    tester,
  ) async {
    await kit.show(tester, const [CodePart('aa\nbb')]);
    await tapAndPump(tester, code);
    codeIn(tester, code).selection = const .collapsed(offset: 4);
    await kit.workspace.apply(
      textEdit(kit.page, kit.blockAt(0), 'aa\nbb', 'aXa\nbb'),
    );
    await tester.pumpAndSettle();
    expect(codeIn(tester, code).selection.baseOffset, 5);
  });

  for (final name in ['a Page title', 'a Chart title']) {
    testWidgets('review saves latest $name after first refusal', (
      tester,
    ) async {
      final writing = writings[name]!;
      await kit.show(tester, writing.parts);
      final gate = kit.core.gate = Completer<void>();
      kit.core.refuseNext = 1;
      await typeInto(tester, writing.field, 'draft');
      await typeInto(tester, writing.field, 'draft plus');
      await letArrive(tester, gate);
      expect(
        (
          writing.stored(),
          shown(tester, writing.field),
          await kit.workspace.mayClose(() {}),
        ),
        ('draft plus', 'draft plus', true),
      );
    });
  }

  testWidgets('a Table name keeps its draft across later renames', (
    tester,
  ) async {
    final writing = writings['a Table name']!;
    await kit.show(tester, writing.parts);
    final table = kit.blockAt(0);
    await writing.open(tester);
    final gate = kit.core.gate = Completer<void>();
    await typeInto(tester, writing.field, 'mine');
    void other(String name) =>
        kit.change(mutation(.renameDatabase, block: table, text: name));
    other('theirs');
    await letArrive(tester, gate);
    expect(writing.stored(), 'theirs');
    expect(await kit.workspace.mayClose(() {}), isFalse);
    other('newer');
    await tester.pumpAndSettle();
    await tap(tester, find.text('Try again'));
    expect(writing.stored(), 'newer');
    await tap(tester, find.text('Try again'));
    expect(writing.stored(), 'mine');
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  for (final name in ['a Page title', 'a Chart title']) {
    for (final discard in [false, true]) {
      testWidgets('review saves retains conflicting $name, discard=$discard', (
        tester,
      ) async {
        final writing = writings[name]!;
        await kit.show(tester, writing.parts);
        final page = name == 'a Page title';
        final gate = kit.core.gate = Completer<void>();
        await typeInto(tester, writing.field, 'mine');
        void other(String name) => kit.change(
          mutation(
            page ? .renamePage : .renameView,
            page: kit.page,
            view: page ? null : kit.views.first.id,
            text: name,
          ),
        );
        other('theirs');
        await letArrive(tester, gate);
        expect(writing.stored(), 'theirs');
        expect(
          (shown(tester, writing.field), await kit.workspace.mayClose(() {})),
          ('mine', false),
        );
        other('newer');
        await tester.pumpAndSettle();
        if (discard) {
          await tap(tester, find.text('Discard change'));
          expect(shown(tester, writing.field), 'newer');
          expect(await kit.workspace.mayClose(() {}), isTrue);
          return;
        }
        await tap(tester, find.text('Try again'));
        expect(writing.stored(), 'newer');
        expect(await kit.workspace.mayClose(() {}), isFalse);
        expectOne(
          inside(
            find.byKey(const Key('unsaved value')),
            find.textContaining('newer'),
          ),
        );
        await tap(tester, find.text('Try again'));
        expect(writing.stored(), 'mine');
        expect(await kit.workspace.mayClose(() {}), isTrue);
      });
    }
    testWidgets('a matching rename settles $name', (tester) async {
      final writing = writings[name]!;
      await kit.show(tester, writing.parts);
      final page = name == 'a Page title';
      final gate = kit.core.gate = Completer<void>();
      await typeInto(tester, writing.field, 'mine');
      kit.change(
        mutation(
          page ? .renamePage : .renameView,
          page: kit.page,
          view: page ? null : kit.views.first.id,
          text: 'mine',
        ),
      );
      await letArrive(tester, gate);
      expect(
        (writing.stored(), await kit.workspace.mayClose(() {})),
        ('mine', true),
      );
    });
  }

  testWidgets('the Page rename dialog keeps a refused title until retry', (
    tester,
  ) async {
    final writing = writings['a Page title']!;
    await kit.show(tester, writing.parts);
    final done = renamePage(
      tester.element(writing.field),
      kit.workspace,
      kit.pages.firstWhere((p) => p.id == kit.page),
    );
    await tester.pumpAndSettle();
    tester.testTextInput.enterText('mine');
    kit.change(mutation(.renamePage, page: kit.page, text: 'theirs'));
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(writing.stored(), 'theirs');
    expect(await kit.workspace.mayClose(() {}), isFalse);
    await tap(tester, find.text('Rename'));
    await done;
    expect(writing.stored(), 'mine');
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  testWidgets('a refused title is taken back unless newer text replaced it', (
    tester,
  ) async {
    final chart = writings['a Chart title']!;
    await compose(tester, chart);
    kit.core.gate = Completer();
    kit.core.refuseNext = 1;
    await typeInto(tester, chart.field, 'draft');
    await composeText(tester, 'draft+1', 5);
    await letArrive(tester, kit.core.gate!);
    expect(shown(tester, chart.field), 'draft+1');
    FocusManager.instance.primaryFocus!.unfocus();
    await tester.pumpAndSettle();
    expect(chart.stored(), 'draft+1');

    kit.core.refuseNext = 1;
    await typeInto(tester, chart.field, 'refused');
    expect(shown(tester, chart.field), 'draft+1');
  });

  testWidgets('a refused title typed again is sent again', (tester) async {
    final chart = writings['a Chart title']!;
    await compose(tester, chart);
    kit.core.gate = Completer();
    kit.core.refuseNext = 1;
    await typeInto(tester, chart.field, 'draft');
    await composeText(tester, 'draft+1', 5);
    await letArrive(tester, kit.core.gate!);
    await typeInto(tester, chart.field, 'draft');
    expect(chart.stored(), 'draft');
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
        view: kit.views.first.id,
        text: 'Elsewhere',
      ),
    );
    await tester.pumpAndSettle();
    expect(shown(tester, chart.field), 'にほん');
  });
}
