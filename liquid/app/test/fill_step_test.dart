import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/local_model.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/local_model.dart';
import 'package:liquid/src/workspace/model_offer.dart';

import 'automations_test.dart' show choose, openAutomations;
import 'core_kit.dart';
import 'core_workspace.dart';
import 'fill_kit.dart';
import 'focus_kit.dart';
import 'row_agents_kit.dart';

const _mac = TargetPlatformVariant({.macOS});

const _notes = [BridgeStep(kind: .notify, cells: [], message: 'Sorted')];

Future<CoreKit> _show(
  WidgetTester tester, {
  BridgeModelStage? stage = .ready,
  List<BridgeRow> rows = const [],
}) async {
  final kit = CoreKit()..model = stage == null ? null : modelAt(stage);
  await kit.show(tester, [TablePart(rows)]);
  return kit;
}

Future<void> _edit(
  WidgetTester tester,
  CoreKit kit,
  BridgeAutomationSetup setup, {
  bool on = false,
}) async {
  final automation = kit.automate(setup, on: on);
  await tester.pumpAndSettle();
  await openAutomations(tester);
  await tap(tester, find.byKey(Key('automation $automation')));
}

BridgeStep _assigned() => BridgeStep(
  kind: .assign,
  cells: const [],
  assign: assignOf(role: canEdit),
);

BridgeWorkspaceAutomation _kept(CoreKit kit) =>
    kit.core.ask(.automations).automations.single;

BridgeFill? _fill(CoreKit kit) => fillOf(_kept(kit).setup);

List<String?> _names(CoreKit kit, List<String> fields) => [
  for (final field in fields) kit.nameOf(field),
];

BridgeRow _sorted(int number) => BridgeRow(
  id: 'r$number',
  cells: [
    BridgeFieldCell(
      field: 'name',
      value: cell(.text, text: 'Row $number is urgent'),
    ),
    BridgeFieldCell(
      field: 'category',
      value: cell(.select, text: 'food'),
    ),
  ],
  computed: const [],
);

Finder get _switch => find.byKey(const Key('automation on'));

bool _canSwitch(WidgetTester tester) =>
    tester.widget<Switch>(_switch).onChanged != null;

void main() {
  testWidgets('the step names what it fills in, from what, how and how sure', (
    tester,
  ) async {
    final kit = await _show(tester);
    await _edit(tester, kit, sorting(kit, steps: _notes), on: true);
    expect(_kept(kit).on_, true);
    await choose(tester, 'add action', 'fill in fields with AI');
    expect(_kept(kit).on_, false);
    expect(_names(kit, _fill(kit)!.fill), ['category']);
    expect(_names(kit, _fill(kit)!.read), ['name']);
    expect(_fill(kit)!.unsure, FillLimit.below60);

    await choose(tester, 'add fill 1', 'Paid');
    expect(_names(kit, _fill(kit)!.fill), ['category', 'paid']);
    await choose(tester, 'add read 1', 'Amount');
    expect(_names(kit, _fill(kit)!.read), ['name', 'amount']);
    await choose(tester, 'unsure 1', 'Leave open below 90 %');
    expect(_fill(kit)!.unsure, FillLimit.below90);
    await choose(tester, 'like 1', 'no rows');
    expect(_fill(kit)!.like, 0);

    final how = find.descendant(
      of: find.byKey(const Key('instruction 1')),
      matching: find.byType(EditableText),
    );
    await tester.enterText(how, 'Food: what one eats.');
    FocusManager.instance.primaryFocus!.unfocus();
    await tester.pumpAndSettle();
    expect(_fill(kit)!.instruction, 'Food: what one eats.');
    expect(_names(kit, _fill(kit)!.fill), ['category', 'paid']);

    final add = find.byKey(const Key('token add action'));
    await tester.ensureVisible(add);
    await tester.pumpAndSettle();
    await tap(tester, add);
    expect(find.text('set a field'), findsOneWidget);
    expect(find.text('fill in fields with AI'), findsNothing);
  });

  testWidgets('without a model the step is not offered', (tester) async {
    final kit = await _show(tester, stage: null);
    await _edit(tester, kit, sorting(kit));
    expect(_canSwitch(tester), false);
    await tap(tester, find.byKey(const Key('remove step 0')));
    await tap(tester, find.byKey(const Key('token add action')));
    expect(find.text('set a field'), findsOneWidget);
    expect(find.text('fill in fields with AI'), findsNothing);
  });

  testWidgets('while the model is missing the step is written but not tried', (
    tester,
  ) async {
    final kit = await _show(tester, stage: .missing, rows: expenseRows);
    await _edit(tester, kit, sorting(kit));
    expect(
      find.text(
        'Not on this Mac yet. Downloads 3.0 GB once and needs about 4 GB of '
        'memory while it works. It suggests values and can be wrong. It sends '
        'your rows nowhere.',
      ),
      findsOneWidget,
    );
    expect(find.text('3 rows you filled in yourself'), findsOneWidget);
    expect(find.text('With 10 it gets better.'), findsOneWidget);
    expect(_canSwitch(tester), false);
    await tap(tester, find.text('Try it'));
    expect(kit.called('try_row'), 0);
    await tap(tester, find.text('Download 3.0 GB'));
    expect(kit.called('load_model'), 1);
    expect(find.textContaining('1.2 of 3.0 GB'), findsOneWidget);
    await tap(tester, find.text('Pause'));
    expect(kit.called('pause_model'), 1);

    kit.core.tellModel(
      modelAt(.tooLittleMemory, needs: 16 << 30, has: 8 << 30),
    );
    await tester.pumpAndSettle();
    expect(
      find.text(
        'Needs 16 GB of memory, this Mac has 8 GB. Switch the Automation on '
        'at another computer.',
      ),
      findsOneWidget,
    );
  }, variant: _mac);

  testWidgets('trying it counts on the rows a person sorted', (tester) async {
    final kit = await _show(
      tester,
      rows: [for (var at = 0; at < 9; at++) _sorted(at)],
    );
    kit.core.tellModel({'sure': 71});
    await _edit(tester, kit, sorting(kit));
    expect(
      find.text(
        'To see how often it is right, fill in 10 rows yourself. There are 9.',
      ),
      findsOneWidget,
    );
    await tap(tester, find.text('Try it'));
    expect(kit.called('try_row'), 0);

    kit.addRows(kit.table, [_sorted(9)]);
    await tap(tester, find.byTooltip('All Automations'));
    await tap(tester, find.byKey(Key('automation ${_kept(kit).id}')));
    await tap(tester, find.text('Try it'));
    expect(kit.called('try_row'), 10);
    expect(find.text('10 of 10'), findsNWidgets(2));
    expect(find.text('0 of 10'), findsOneWidget);
    expect(
      find.text(
        'Tried on the 10 rows you sorted yourself. New rows can turn out '
        'differently.',
      ),
      findsOneWidget,
    );
    await tap(tester, find.text('Leave open below 90 %'));
    expect(_fill(kit)!.unsure, FillLimit.below90);
    expect(find.text('10 of 10'), findsNWidgets(2));
  });

  testWidgets('switching on says what is read and asks about outside rows', (
    tester,
  ) async {
    final kit = await _show(tester);
    await _edit(tester, kit, sorting(kit, more: [_assigned()]));
    await tap(tester, _switch);
    expect(find.text('Switch on “Sort new rows” on this Mac?'), findsOneWidget);
    expect(find.text('Name of each new row'), findsOneWidget);
    expect(
      find.textContaining('set an agent to work in acme-api'),
      findsOneWidget,
    );
    await tap(tester, find.text('Cancel'));
    expect(_kept(kit).on_, false);

    kit.core.refuseKinds = {.setAutomation};
    await tap(tester, _switch);
    await tap(tester, find.text('Agents may work on rows from outside'));
    await tap(tester, find.text('Switch on'));
    expect(_kept(kit).on_, false);

    kit.core.refuseKinds = {};
    await tap(tester, _switch);
    await tap(tester, find.text('Agents may work on rows from outside'));
    await tap(tester, find.text('Switch on'));
    expect(_kept(kit).on_, true);
    expect(_kept(kit).setup.outside, true);

    await tap(tester, find.byKey(const Key('automation actions')));
    await tap(tester, find.text('Agents may work on rows from outside'));
    expect(_kept(kit).setup.outside, false);
    await tap(tester, find.byKey(const Key('automation actions')));
    await tap(tester, find.text('Agents may work on rows from outside'));
    expect(_kept(kit).setup.outside, false);
    await tap(tester, find.text('Allow'));
    expect(_kept(kit).setup.outside, true);
  }, variant: _mac);

  for (final (index, step) in ['fill', 'assign'].indexed) {
    testWidgets(
      'the permission for rows from outside goes with the $step step',
      (tester) async {
        final kit = await _show(tester);
        await _edit(
          tester,
          kit,
          sorting(kit, more: [_assigned()], outside: true),
        );
        expect(_kept(kit).setup.outside, true);
        await tap(tester, find.byKey(Key('remove step $index')));
        expect(_kept(kit).setup.outside, false);
        if (step == 'assign') return;
        await tester.ensureVisible(find.byKey(const Key('token add action')));
        await tap(tester, find.byKey(const Key('token add action')));
        await tap(tester, find.text('fill in fields with AI').last);
        expect(_fill(kit), isNotNull);
        expect(_kept(kit).setup.outside, false);
        await tap(tester, find.byKey(const Key('automation actions')));
        expect(
          find.text('Agents may work on rows from outside'),
          findsOneWidget,
        );
      },
      variant: _mac,
    );
  }

  testWidgets('a Table with a mostly empty field offers one setup for all', (
    tester,
  ) async {
    final kit = await _show(
      tester,
      stage: .missing,
      rows: [...expenses, for (var at = 0; at < 10; at++) namedRow(at + 10)],
    );
    const offer =
        'Category is empty in 10 of 12 rows. AI can fill it in on this Mac.';
    expect(find.text(offer), findsOneWidget);
    await tester.pump(ModelOffer.seenAfter + const Duration(seconds: 1));
    expect(kit.core.remembered('model offers'), contains('"table":{"days":["'));
    expect(kit.called('load_model'), 0);

    await tap(tester, find.text('Set up…'));
    expect(find.text('The 10 empty ones now'), findsOneWidget);
    await tap(tester, find.text('Every new one'));
    await tap(tester, find.text('Download and start'));
    final made = _kept(kit);
    expect(_names(kit, _fill(kit)!.fill), ['category']);
    expect(made.setup.trigger!.table, kit.table);
    expect(made.on_, false);
    expect(kit.core.called('fill_empty_rows').single['automation'], made.id);
    expect(kit.called('load_model'), 1);
    expect(kit.asks, hasLength(10));
    expect(find.text(offer), findsNothing);
  }, variant: _mac);

  testWidgets('More settings opens the setup as an Automation', (tester) async {
    final kit = await _show(
      tester,
      stage: .missing,
      rows: [for (var at = 0; at < 10; at++) namedRow(at)],
    );
    await tap(tester, find.text('Set up…'));
    await tap(tester, find.text('More settings'));
    expect(kit.called('load_model'), 0);
    expect(_kept(kit).on_, false);
    expect(find.byKey(const Key('automation name')), findsOneWidget);
    expect(find.byKey(const Key('token fill 0 0')), findsOneWidget);
  }, variant: _mac);

  testWidgets('a new Automation offers the step until a person hides it', (
    tester,
  ) async {
    final kit = await _show(tester, stage: .missing);
    await _edit(tester, kit, sorting(kit, steps: const []));
    final offer = find.text(
      'AI can fill in Category of each new row, on this Mac.',
    );
    expect(offer, findsOneWidget);
    await tap(tester, find.text('Add step'));
    expect(_names(kit, _fill(kit)!.fill), ['category']);
    expect(offer, findsNothing);
    await tap(tester, find.byKey(const Key('remove step 0')));
    expect(offer, findsOneWidget);
    await tap(tester, find.byTooltip('Don’t show this here'));
    expect(offer, findsNothing);
  }, variant: _mac);

  testWidgets('the Table says how far the model is and stops when told', (
    tester,
  ) async {
    final kit = await _show(
      tester,
      stage: .missing,
      rows: [for (var at = 0; at < 2; at++) namedRow(at)],
    );
    kit.fillEmpty(kit.automate(sorting(kit)));
    kit.core.tellModel(modelAt(.loading, loaded: 1200000000));
    await tester.pumpAndSettle();
    expect(
      find.text('Local model, 1.2 of 3.0 GB, then it starts'),
      findsOneWidget,
    );
    await tap(tester, find.text('Pause'));
    expect(kit.called('pause_model'), 1);

    final piece = kit.core.holds['work_on_next'] = Completer();
    kit.core.tellModel(modelAt(.ready));
    await tester.pumpAndSettle();
    expect(find.text('AI fills in Category, 0 of 2'), findsOneWidget);
    await tap(tester, find.text('Stop'));
    expect(kit.asks, isEmpty);
    expect(kit.called('cancel_model'), 1);
    expect(find.textContaining('AI fills in'), findsNothing);
    piece.complete();
    await tester.pumpAndSettle();
    expect([kit.categoryOf('r0'), kit.categoryOf('r1')], [null, null]);
  });

  testWidgets('many rows at once ask which of them to fill in', (tester) async {
    final kit = await _show(tester);
    kit.automate(sorting(kit));
    kit.addRows(kit.table, [for (var at = 0; at < 12; at++) namedRow(at)]);
    await tester.pump(LocalModelState.burst);
    await tester.pumpAndSettle();
    expect(find.text('Let AI fill in 12 rows at once?'), findsOneWidget);
    await tap(tester, find.text('Fill in the first 5'));
    final chosen = [for (var at = 0; at < 12; at++) kit.categoryOf('r$at')];
    expect(chosen.nonNulls, List.filled(5, 'home'));
    expect(kit.asks, isEmpty);
  });
}
