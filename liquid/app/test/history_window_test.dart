import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/history_line.dart';
import 'package:liquid/src/workspace/history_ways.dart' show RestoreDialog;
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/section/section_model.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

const _minute = Duration(minutes: 1);
const _pause = Duration(minutes: 10);
const _edited = 'Edited text on “Launch plan”';

Finder inHistory(Finder finder) =>
    inside(find.byKey(const Key('history')), finder);

Finder row(String title) =>
    find.bySemanticsLabel(RegExp('^\\d+:\\d+, ${RegExp.escape(title)}, by '));

Finder button(String label) => inHistory(find.text(label));

final opened = inside(
  find.byKey(const Key('filter page')),
  find.text('Launch plan'),
);

extension on CoreKit {
  void write(BridgeSectionEdit edit, {Duration after = _minute}) {
    core.pass(after);
    change(
      mutation(.editSection, page: page, block: blockAt(0), edits: [edit]),
    );
  }

  Future<void> plan(WidgetTester tester) async {
    await show(tester, const [TextPart('Reach 200 visitors')]);
    change(mutation(.renamePage, page: page, text: 'Launch plan'));
    write(edit(.splice, at: 7, end: 10, text: '400'), after: _pause);
    write(edit(.style, at: 0, style: .heading1));
    write(edit(.style, at: 0, style: .todo));
  }
}

Future<void> settled(WidgetTester tester) async {
  await tester.pump(const Duration(milliseconds: 300));
  await tester.pumpAndSettle();
}

Future<void> openHistory(WidgetTester tester) async {
  await tap(tester, find.byTooltip('Page history'));
  await settled(tester);
}

Future<void> choose(WidgetTester tester, Finder target) async {
  await tap(tester, target);
  await settled(tester);
}

void main() {
  testWidgets('History renders the row before and after a move', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, const [TablePart([])]);
    final to = kit.core.tables.single.id;
    final area = kit.core.areas.first.id;
    final from = kit
        .change(mutation(.createTable, area: area, text: 'Open'))
        .block!;
    final row = kit.change(mutation(.addRow, block: from)).row!;
    final page = kit.core.ask(.rowPage, block: from, row: row).rowPage!.page;
    kit.change(mutation(.addSection, page: page, text: 'Call Pat'));
    final before = kit.core.entries(page: page).first.actions.first;
    kit.core.pass(_pause);
    kit.core.person({
      'MoveRows': {
        'from': from,
        'to': to,
        'rows': [row],
        'fields': [],
      },
    });
    final moved = kit.core.ask(.rowPage, page: page).rowPage!;
    expect(moved.table, to);
    kit.workspace.openRowPage(moved);
    await settled(tester);
    await openHistory(tester);
    final fields = inHistory(find.byKey(const Key('row page rule')));
    expect(fields, findsOneWidget);
    await choose(
      tester,
      find
          .byWidgetPredicate(
            (w) => w is HistoryRow && w.line.actions.contains(before),
          )
          .first,
    );
    expect(fields, findsOneWidget);
  });

  testWidgets('Restore explains a skipped move before saving', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [TablePart([])]);
    final to = kit.core.tables.single.id;
    final area = kit.core.areas.first.id;
    final from = kit
        .change(mutation(.createTable, area: area, text: 'Open'))
        .block!;
    final row = kit.change(mutation(.addRow, block: from)).row!;
    kit.core.person({
      'MoveRows': {
        'from': from,
        'to': to,
        'rows': [row],
        'fields': [],
      },
    });
    final moved = kit.core.entries().first;
    await kit.workspace.revertChanges(moved.actions);
    for (final other in [false, true]) {
      if (other) kit.change(mutation(.addRow, block: to));
      unawaited(
        showDialog<bool>(
          context: tester.element(find.byTooltip('Page history')),
          builder: (_) => RestoreDialog(
            state: kit.workspace,
            page: kit.page,
            line: HistoryLine([moved]),
          ),
        ),
      );
      await settled(tester);
      expectOne(find.text('Moved rows stay in their current Tables.'));
      expectNone(find.textContaining('The whole Page returns'));
      expect(
        find.text('Nothing else would change.'),
        other ? findsNothing : findsOneWidget,
      );
      expect(
        find.textContaining('This adds a new entry'),
        other ? findsOneWidget : findsNothing,
      );
      await key(tester, .escape);
    }
  });

  testWidgets(
    'History follows outside changes and undo without losing selection',
    (tester) async {
      final kit = CoreKit();
      await kit.plan(tester);
      await openHistory(tester);
      Iterable<HistoryRow> rows() => tester.widgetList(find.byType(HistoryRow));
      String selected() => rows().singleWhere((row) => row.chosen).line.id.$1;
      final chosen = selected();
      kit.write(edit(.insert, at: 1, text: 'Now '), after: _pause);
      await settled(tester);
      final latest = kit.core.entries().first.actions.first;
      expect(rows().first.line.actions, contains(latest));
      expect(selected(), chosen);
      await undo(tester);
      await settled(tester);
      expect(kit.texts, ['Reach 400 visitors']);
      expect(rows().any((row) => row.line.first.undone), isTrue);
      expect(selected(), chosen);
      await kit.workspace.redo();
      await settled(tester);
      expect(
        rows().first.line.actions,
        contains(kit.core.entries().first.actions.first),
      );
      expect(selected(), chosen);
    },
  );

  testWidgets('Tab stays in History', (tester) async {
    final kit = CoreKit();
    await kit.plan(tester);
    await tap(tester, section(0));
    final background = primaryFocus!;
    await openHistory(tester);
    background.requestFocus();
    await tester.pumpAndSettle();
    expect(background.hasFocus, isFalse);
    for (var i = 0; i < 24; i++) {
      await tester.sendKeyEvent(.tab);
      await tester.pumpAndSettle();
      expect(
        inHistory(find.bySubtype<Focus>()).evaluate(),
        contains(primaryFocus!.context),
      );
    }
  });

  testWidgets('from a Page the window opens on it, shows quick changes as one '
      'line on the Page as it was then, and reverts them together', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final kit = CoreKit();
    await kit.plan(tester);
    await openHistory(tester);

    expectOne(opened);
    expectOne(row('$_edited and 2 more'));
    expectNone(row(_edited));
    expect(find.semantics.byValue(RegExp('added: 400')), findsOne);
    expect(find.semantics.byValue(RegExp('removed: 200')), findsOne);

    await tap(tester, inHistory(find.byTooltip('Show the 3 changes')).first);
    expect(row(_edited), findsNWidgets(3));
    await tap(tester, button('Revert 3 changes'));
    expect(kit.texts, ['Reach 200 visitors']);
    semantics.dispose();
  });

  testWidgets('a version compares with now, and Restore lists what changes, '
      'asking anew when something changed in between', (tester) async {
    final semantics = tester.ensureSemantics();
    final kit = CoreKit();
    await kit.plan(tester);
    await openHistory(tester);
    await tap(tester, inHistory(find.byTooltip('Show the 3 changes')).first);
    await choose(tester, row(_edited).last);
    await choose(tester, button('Compare with now'));
    expectOne(
      find.text(
        'Restoring brings back what is underlined and removes what is '
        'struck through.',
      ),
    );
    await tap(tester, button('Restore version…'));
    expectOne(find.text('Reach 400 visitors'));
    expectOne(find.text('Comes back: Paragraph'));

    kit.write(edit(.insert, at: 1, text: 'We '));
    await tap(tester, find.text('Restore version'));
    expectOne(find.text('Something changed since. This is the new list.'));
    final earlier = kit.core.gate = Completer<void>();
    unawaited(
      kit.workspace.apply(
        mutation(.createPage, area: kit.core.areas.first.id, text: 'Other'),
      ),
    );
    final before = kit.core.called('restore').length;
    await tester.tap(find.text('Restore version'));
    await tester.tap(find.text('Restore version'));
    await tester.pump(_minute);
    expect(kit.texts, ['We Reach 400 visitors']);
    kit.core.gate = null;
    earlier.complete();
    await settled(tester);
    expect(kit.texts, ['Reach 400 visitors']);
    expectNone(find.textContaining('Restore “Launch plan” from'));
    expect(kit.core.called('restore').length, before + 1);
    semantics.dispose();
  });

  testWidgets('all nine changes can be read before a restore', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, [for (var i = 0; i < 9; i++) TextPart('Before $i')]);
    kit.change(mutation(.renamePage, page: kit.page, text: 'Launch plan'));
    kit.write(edit(.insert, at: 1, text: 'Old '), after: _pause);
    kit.core.pass(_pause);
    for (var i = 0; i < 9; i++) {
      kit.change(
        mutation(
          .editSection,
          page: kit.page,
          block: kit.blockAt(i),
          edits: [edit(.insert, at: 1, text: 'New ')],
        ),
      );
      kit.core.pass(_minute);
    }
    await openHistory(tester);
    await choose(tester, row(_edited).first);
    await tap(tester, button('Restore version…'));
    final rows = find.textContaining('Comes back: ', findRichText: true);
    expect(rows, findsNWidgets(8));
    final more = find.text('Show 1 more change');
    expectOne(more);
    await tester.ensureVisible(more);
    await tap(tester, more);
    expect(rows, findsNWidgets(9));
    expect(
      inside(
        find.byType(RestoreDialog),
        find.textContaining('New ', findRichText: true),
      ),
      findsNWidgets(9),
    );
    await tap(tester, find.text('Cancel'));
  });
}
