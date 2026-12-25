import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/diff/diff_lines.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/section/section_model.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

final _history = find.byKey(const Key('page history'));

Finder _reads(String text) => find.byWidgetPredicate(
  (widget) =>
      widget is RichText &&
      widget.text.toPlainText(includeSemanticsLabels: false) == text,
  description: 'visible text "$text"',
);

Finder _shown(Finder finder) => inside(_history, finder);

extension on CoreKit {
  void later() => core.pass(const Duration(minutes: 10));

  void write(int index, List<BridgeSectionEdit> edits) => change(
    mutation(.editSection, page: page, block: blockAt(index), edits: edits),
  );

  void amount(String row, double amount) => change(
    mutation(
      .setCell,
      block: core.tables.single.id,
      row: id(row),
      field: id('amount'),
      cell: cell(.number, number: amount),
    ),
  );
}

Future<void> _settle(WidgetTester tester) async {
  await tester.pump(const Duration(milliseconds: 300));
  await tester.pumpAndSettle();
}

Future<void> _open(WidgetTester tester) async {
  await tap(tester, find.byTooltip('Page history'));
  await _settle(tester);
}

Future<void> _choose(WidgetTester tester, int index) async {
  final list = find.byKey(const Key('page versions'));
  await tester.tap(inside(list, find.byType(InkWell)).at(index));
  await _settle(tester);
}

void main() {
  testWidgets('a version marks what its author changed, steps through it and '
      'shows the plain Page once Show changes is turned off', (tester) async {
    final kit = CoreKit();
    const text = 'We meet in May\nOne\nTwo\nThree\nFour\nFive\nBring a coat';
    await kit.show(tester, const [TextPart(text)]);
    kit
      ..later()
      ..write(0, [
        edit(
          .splice,
          at: text.indexOf('coat') + 1,
          end: text.length + 1,
          text: 'hat',
        ),
        edit(.splice, at: 12, end: 15, text: 'June'),
      ]);
    await _open(tester);
    expectOne(_shown(_reads('We meet in MayJune')));
    expectOne(_shown(_reads('Bring a coathat')));
    expectOne(_shown(_reads('1 of 2')));
    await tap(tester, _shown(find.byTooltip('Next change')));
    expectOne(_shown(_reads('2 of 2')));
    await tap(tester, _shown(find.byTooltip('Next change')));
    expectOne(_shown(_reads('1 of 2')));

    expectNone(_shown(_reads('Three')));
    await tap(tester, _shown(find.text('Show 3 unchanged paragraphs')));
    expectOne(_shown(_reads('Three')));

    await tap(tester, _shown(find.text('Show changes')));
    expectOne(_shown(_reads('We meet in June')));
    expectNone(_shown(find.byTooltip('Next change')));
    await tap(tester, find.byTooltip('Close'));
    await _open(tester);
    expectOne(_shown(_reads('We meet in June')));
    await tap(tester, _shown(find.text('Show changes')));
    expectOne(_shown(_reads('We meet in MayJune')));

    await _choose(tester, 1);
    expectOne(_shown(_reads('We meet in May')));
    expectOne(
      _shown(
        find.text('The first version: there is none before it to compare with'),
      ),
    );
    await tap(tester, _shown(find.text('Show changes')));
    expect(kit.core.remembered('show changes'), isNot('off'));
  });

  testWidgets('a Table lists the first rows that differ and the others when '
      'asked, and code shows its lines', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, [
      TablePart([for (var row = 1; row < 9; row++) namedRow(row)]),
      const CodePart('let a = 1;\nlet b = 2;\n'),
    ]);
    kit.later();
    for (var row = 1; row < 9; row++) {
      kit.amount('r$row', row * 10);
    }
    kit.change(
      mutation(
        .editText,
        page: kit.page,
        block: kit.blockAt(1),
        at: 'let a = 1;\nlet b = '.length,
        delete: 1,
        text: '3',
      ),
    );
    await _open(tester);
    expectOne(_shown(find.textContaining('8 rows changed')));
    expectOne(_shown(_reads('Amount 30')));
    expectNone(_shown(_reads('Amount 40')));
    await tap(tester, _shown(find.text('Show 5 more rows')));
    expectOne(_shown(_reads('Amount 80')));
    final lines = tester.widgetList<UnifiedLineRow>(
      _shown(find.byType(UnifiedLineRow)),
    );
    expect(
      [
        for (final UnifiedLineRow(:line) in lines)
          if (line.kind == .removed || line.kind == .added)
            (line.kind == .added, line.text),
      ],
      [(false, 'let b = 2;'), (true, 'let b = 3;')],
    );
  });

  testWidgets("an App's changed files stand one below the other and fold as "
      'in the Diff', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [
      AppPart(
        'Habits',
        code:
            'import { app } from "liquid:app";\n'
            'export default app({ tables: {} });\n',
      ),
    ]);
    kit.later();
    void write(String mutation, Map<String, Object?> change) =>
        kit.core.person({
          mutation: {'page': kit.page, 'block': kit.blockAt(0), ...change},
        });
    write('SetAppDraftFile', {'path': 'notes.ts', 'text': 'let swims = 1;'});
    write('SetAppDraftSummary', {'summary': 'Adds swims'});
    write('SetAppDraftCheck', {'summary': 'built'});
    write('ApplyAppDraft', {'number': 2});
    await _open(tester);
    final line = _shown(find.byType(UnifiedLineRow));
    expect(line, findsWidgets);
    expectOne(_shown(find.text('+1 −0')));
    await tap(tester, _shown(find.text('notes.ts')));
    expectNone(line);
  });

  testWidgets('a calculated value tells the result of that day when asked, '
      'also without the changes', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, [const TextPart('Sum: '), TablePart(expenseRows)]);
    final (table, amount) = (kit.core.tables.single.id, kit.id('amount'));
    kit
      ..later()
      ..write(0, [edit(.value, at: 6, text: 'SUM({$table.$amount})')])
      ..later()
      ..amount('r1', 1000);
    await tester.pumpAndSettle();
    await _open(tester);
    await _choose(tester, 1);
    final (now, then) = ('2046', '1130.2');
    final card = find.byKey(const Key('value card'));
    Future<void> ask() async {
      await tester.tap(_shown(find.text(now)).last);
      await _settle(tester);
      expectOne(inside(card, find.text('SUM(Expenses.Amount)')));
      await tester.tap(inside(card, find.textContaining('Show the result')));
      await _settle(tester);
      expectOne(inside(card, find.text(then)));
      await tester.tapAt(tester.getTopLeft(_history) + const Offset(20, 20));
      await _settle(tester);
      expectNone(card);
    }

    await ask();
    await tap(tester, _shown(find.text('Show changes')));
    await ask();
  });

  testWidgets('a narrow window lists the versions behind the name, and an '
      'older one says what restoring it takes away', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [TextPart('May')]);
    kit
      ..later()
      ..change(
        mutation(
          .addSection,
          page: kit.page,
          after: kit.core.viewsOf(kit.page).last.id,
          text: 'Drinks',
        ),
      );
    await tester.binding.setSurfaceSize(const Size(700, 900));
    await tester.pumpAndSettle();
    await _open(tester);
    expectNone(find.byKey(const Key('page versions')));
    await tap(tester, find.byKey(const Key('open versions')));
    await _choose(tester, 1);
    expectNone(find.byKey(const Key('page versions')));
    expectOne(_shown(find.text('Restoring removes 1 Block added since')));
  });
}
