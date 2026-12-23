import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/local_model.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/local_model.dart';
import 'package:liquid/src/workspace/model_offer.dart';

import 'fake_workspace.dart';
import 'fill_kit.dart';
import 'focus_kit.dart';
import 'page_kit.dart';
import 'row_agents_kit.dart';

const _mac = TargetPlatformVariant({.macOS});

Future<(PageKit, String)> _show(
  WidgetTester tester, {
  BridgeModelStage? stage = .ready,
  List<BridgeRow> rows = const [],
  BridgeWorkspaceAutomation Function(String table)? automation,
  int needs = 0,
  int has = 0,
}) async {
  final kit = PageKit();
  await kit.show(tester, [TablePart(rows)]);
  final table = kit.fake.databases.keys.single;
  if (automation != null) kit.fake.automations.add(automation(table));
  kit.fake
    ..announce(const BridgeResource(kind: .automations))
    ..setModel(
      stage == null ? null : localModelAt(stage, needs: needs, has: has),
    );
  await tester.pumpAndSettle();
  return (kit, table);
}

Future<void> _edit(WidgetTester tester) async {
  await tap(tester, find.byKey(const Key('sidebar automations')));
  await tap(tester, find.byKey(const Key('automation a1')));
}

Future<void> _choose(WidgetTester tester, String token, String choice) async {
  await tap(tester, find.byKey(Key('token $token')));
  await tap(tester, find.text(choice).last);
}

BridgeFill _saved(PageKit kit) =>
    fillOf(kit.applied(.setAutomation).last.automationSetup!)!;

Finder get _switch => find.byKey(const Key('automation on'));

bool _canSwitch(WidgetTester tester) =>
    tester.widget<Switch>(_switch).onChanged != null;

void main() {
  testWidgets('the step names what it fills in, from what, how and how sure', (
    tester,
  ) async {
    final (kit, _) = await _show(
      tester,
      automation: (table) => BridgeWorkspaceAutomation(
        missing: const [],
        id: 'a1',
        setup: BridgeAutomationSetup(
          name: 'Sort',
          trigger: BridgeTrigger(kind: .rowAdded, table: table),
          conditions: const [],
          steps: const [],
        ),
        on_: true,
        role: canEdit,
      ),
    );
    await _edit(tester);
    await _choose(tester, 'add action', 'fill in fields with AI');
    expect(kit.fake.automations.single.on_, false);
    expect(_saved(kit).fill, ['category']);
    expect(_saved(kit).read, ['name']);
    expect(_saved(kit).unsure, BridgeUnsure.below60);

    await _choose(tester, 'add fill 0', 'Paid');
    expect(_saved(kit).fill, ['category', 'paid']);
    await _choose(tester, 'add read 0', 'Amount');
    expect(_saved(kit).read, ['name', 'amount']);
    await _choose(tester, 'unsure 0', 'Leave open below 90 %');
    expect(_saved(kit).unsure, BridgeUnsure.below90);
    await _choose(tester, 'like 0', 'no rows');
    expect(_saved(kit).like, 0);

    final how = find.descendant(
      of: find.byKey(const Key('instruction 0')),
      matching: find.byType(EditableText),
    );
    await tester.enterText(how, 'Food: what one eats.');
    FocusManager.instance.primaryFocus!.unfocus();
    await tester.pumpAndSettle();
    expect(_saved(kit).instruction, 'Food: what one eats.');
    expect(_saved(kit).fill, ['category', 'paid']);

    await tap(tester, find.byKey(const Key('token add action')));
    expect(find.text('fill in fields with AI'), findsNothing);
  });

  testWidgets('without a model the step is not offered', (tester) async {
    await _show(
      tester,
      stage: null,
      automation: (table) => filling(table, on: false),
    );
    await _edit(tester);
    expect(_canSwitch(tester), false);
    await tap(tester, find.byKey(const Key('remove step 0')));
    await tap(tester, find.byKey(const Key('token add action')));
    expect(find.text('set a field'), findsOneWidget);
    expect(find.text('fill in fields with AI'), findsNothing);
  });

  testWidgets('while the model is missing the step is written but not tried', (
    tester,
  ) async {
    final (kit, _) = await _show(
      tester,
      stage: .missing,
      automation: (table) => filling(table, on: false),
    );
    kit.fake.sortedRows = ['r1', 'r2', 'r3'];
    await _edit(tester);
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
    expect(kit.fake.modelCalls, isEmpty);
    await tap(tester, find.text('Download 3.0 GB'));
    expect(kit.fake.modelCalls, ['load']);

    kit.fake.setModel(localModelAt(.loading, loaded: 1200000000));
    await tester.pumpAndSettle();
    expect(find.text('1.2 of 3.0 GB'), findsOneWidget);
    await tap(tester, find.text('Pause'));
    expect(kit.fake.modelCalls, ['load', 'pause']);

    kit.fake.setModel(
      localModelAt(.tooLittleMemory, needs: 16 << 30, has: 8 << 30),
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
    final (kit, _) = await _show(
      tester,
      automation: (table) => filling(table, on: false),
    );
    kit.fake
      ..sortedRows = [for (var at = 0; at < 9; at++) 'r$at']
      ..trialCounts = const [
        BridgeTrialCount(filled: 1, wrong: 1),
        BridgeTrialCount(filled: 1, wrong: 0),
        BridgeTrialCount(filled: 0, wrong: 0),
      ];
    await _edit(tester);
    expect(
      find.text(
        'To see how often it is right, fill in 10 rows yourself. There are 9.',
      ),
      findsOneWidget,
    );
    await tap(tester, find.text('Try it'));
    expect(kit.fake.modelCalls, isEmpty);

    await tap(tester, find.byKey(const Key('automations back')));
    kit.fake.sortedRows = [for (var at = 0; at < 10; at++) 'r$at'];
    await tap(tester, find.byKey(const Key('automation a1')));
    await tap(tester, find.text('Try it'));
    expect(kit.fake.modelCalls, hasLength(10));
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
    expect(_saved(kit).unsure, BridgeUnsure.below90);
    expect(find.text('10 of 10'), findsNWidgets(2));
  });

  testWidgets('switching on says what is read and asks about outside rows', (
    tester,
  ) async {
    final (kit, _) = await _show(
      tester,
      automation: (table) => filling(
        table,
        on: false,
        more: [
          BridgeStep(
            kind: .assign,
            cells: const [],
            assign: assignOf(role: canEdit),
          ),
        ],
      ),
    );
    await _edit(tester);
    await tap(tester, _switch);
    expect(find.text('Switch on “Sort new rows” on this Mac?'), findsOneWidget);
    expect(find.text('Name of each new row'), findsOneWidget);
    expect(
      find.textContaining('set an agent to work in acme-api'),
      findsOneWidget,
    );
    await tap(tester, find.text('Cancel'));
    expect(kit.fake.automations.single.on_, false);

    kit.fake.refuseKinds = {.setAutomation};
    await tap(tester, _switch);
    await tap(tester, find.text('Agents may work on rows from outside'));
    await tap(tester, find.text('Switch on'));
    expect(kit.fake.automations.single.on_, false);

    kit.fake.refuseKinds = {};
    await tap(tester, _switch);
    await tap(tester, find.text('Agents may work on rows from outside'));
    await tap(tester, find.text('Switch on'));
    expect(kit.fake.automations.single.on_, true);
    expect(kit.fake.automations.single.setup.outside, true);

    await tap(tester, find.byKey(const Key('automation actions')));
    await tap(tester, find.text('Agents may work on rows from outside'));
    expect(kit.fake.automations.single.setup.outside, false);
    await tap(tester, find.byKey(const Key('automation actions')));
    await tap(tester, find.text('Agents may work on rows from outside'));
    expect(kit.fake.automations.single.setup.outside, false);
    await tap(tester, find.text('Allow'));
    expect(kit.fake.automations.single.setup.outside, true);
  }, variant: _mac);

  for (final (index, step) in ['fill', 'assign'].indexed) {
    testWidgets(
      'the permission for rows from outside goes with the $step step',
      (tester) async {
        final assign = BridgeStep(
          kind: .assign,
          cells: const [],
          assign: assignOf(role: canEdit),
        );
        final (kit, _) = await _show(
          tester,
          automation: (table) =>
              filling(table, on: false, more: [assign], outside: true),
        );
        await _edit(tester);
        BridgeAutomationSetup last() =>
            kit.applied(.setAutomation).last.automationSetup!;
        await tap(tester, find.byKey(Key('remove step $index')));
        expect(last().outside, false);
        if (step == 'assign') return;
        await tap(tester, find.byKey(const Key('token add action')));
        await tap(tester, find.text('fill in fields with AI').last);
        expect(fillOf(last()), isNotNull);
        expect(last().outside, false);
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
    final (kit, table) = await _show(
      tester,
      stage: .missing,
      rows: [...expenses, for (var at = 0; at < 10; at++) namedRow(at + 10)],
    );
    const offer =
        'Category is empty in 10 of 12 rows. AI can fill it in on this Mac.';
    expect(find.text(offer), findsOneWidget);
    await tester.pump(ModelOffer.seenAfter + const Duration(seconds: 1));
    expect(kit.fake.device['model offers'], contains('"table":{"days":["'));
    expect(kit.fake.modelCalls, isEmpty);

    await tap(tester, find.text('Set up…'));
    expect(find.text('The 10 empty ones now'), findsOneWidget);
    await tap(tester, find.text('Every new one'));
    await tap(tester, find.text('Download and start'));
    final made = kit.fake.automations.single;
    expect(fillOf(made.setup)!.fill, ['category']);
    expect(made.setup.trigger!.table, table);
    expect(made.on_, false);
    expect(kit.fake.modelCalls, ['fill ${made.id}', 'load']);
    expect(find.text(offer), findsNothing);
  }, variant: _mac);

  testWidgets('More settings opens the setup as an Automation', (tester) async {
    final (kit, _) = await _show(
      tester,
      stage: .missing,
      rows: [for (var at = 0; at < 10; at++) namedRow(at)],
    );
    await tap(tester, find.text('Set up…'));
    await tap(tester, find.text('More settings'));
    expect(kit.fake.modelCalls, isEmpty);
    expect(kit.fake.automations.single.on_, false);
    expect(find.byKey(const Key('automation name')), findsOneWidget);
    expect(find.byKey(const Key('token fill 0 0')), findsOneWidget);
  }, variant: _mac);

  testWidgets('a new Automation offers the step until a person hides it', (
    tester,
  ) async {
    final (kit, _) = await _show(
      tester,
      stage: .missing,
      automation: (table) => BridgeWorkspaceAutomation(
        missing: const [],
        id: 'a1',
        setup: BridgeAutomationSetup(
          name: 'Sort',
          trigger: BridgeTrigger(kind: .rowAdded, table: table),
          conditions: const [],
          steps: const [],
        ),
        on_: false,
        role: canEdit,
      ),
    );
    await _edit(tester);
    final offer = find.text(
      'AI can fill in Category of each new row, on this Mac.',
    );
    expect(offer, findsOneWidget);
    await tap(tester, find.text('Add step'));
    expect(_saved(kit).fill, ['category']);
    expect(offer, findsNothing);
    await tap(tester, find.byKey(const Key('remove step 0')));
    expect(offer, findsOneWidget);
    await tap(tester, find.byTooltip('Don’t show this here'));
    expect(offer, findsNothing);
  }, variant: _mac);

  testWidgets('the Table says how far the model is and stops when told', (
    tester,
  ) async {
    final (kit, table) = await _show(
      tester,
      stage: .loading,
      automation: filling,
      rows: expenses,
    );
    kit.fake.setModel(localModelAt(.loading, loaded: 1200000000));
    kit.fake.setAsks([
      for (final row in ['r1', 'r2']) asked(row, table: table, confirmed: true),
    ]);
    await tester.pumpAndSettle();
    expect(
      find.text('Local model, 1.2 of 3.0 GB, then it starts'),
      findsOneWidget,
    );
    await tap(tester, find.text('Pause'));
    expect(kit.fake.modelCalls, ['pause']);

    kit.fake
      ..turns.addAll(const [BridgeModelTurn(kind: .idle, ran: [])])
      ..setModel(localModelAt(.ready));
    await tester.pumpAndSettle();
    expect(find.text('AI fills in Category, 0 of 2'), findsOneWidget);
    await tap(tester, find.text('Stop'));
    expect(kit.fake.askList, isEmpty);
    expect(find.textContaining('AI fills in'), findsNothing);
  });

  testWidgets('many rows at once ask which of them to fill in', (tester) async {
    final (kit, table) = await _show(
      tester,
      automation: filling,
      rows: expenses,
    );
    kit.fake.setAsks([
      for (var at = 0; at < 12; at++) asked('$at', table: table),
    ]);
    await tester.pump(LocalModelState.burst);
    await tester.pumpAndSettle();
    expect(find.text('Let AI fill in 12 rows at once?'), findsOneWidget);
    await tap(tester, find.text('Fill in the first 5'));
    expect(kit.fake.modelCalls, ['confirm 5', 'decline 7']);
  });
}
