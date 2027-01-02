import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/local_model.dart';
import 'package:liquid/src/agent/local_model_pane.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/workspace/table_model_line.dart';
import 'package:liquid/src/workspace/local_model.dart';
import 'package:liquid/src/workspace/model_offer.dart';

import 'core_kit.dart';
import 'fill_kit.dart';
import 'focus_kit.dart';

const _mac = TargetPlatformVariant({.macOS});

Future<(CoreKit, List<String>)> _show(
  WidgetTester tester,
  Map<String, Object?> model, {
  double width = 900,
  int rows = 0,
}) async {
  await tester.binding.setSurfaceSize(Size(width, 900));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final kit = CoreKit()..model = model;
  await kit.connected(rows: [for (var at = 0; at < rows; at++) namedRow(at)]);
  final automation = kit.automate(sorting(kit));
  final opened = <String>[];
  await showAlone(
    tester,
    Scaffold(
      body: Column(
        children: [
          TableModelLine(
            state: kit.workspace,
            table: kit.table,
            database: kit.core.database(kit.table),
            revision: 1,
            held: const [],
            onHeld: (_) {},
          ),
          Expanded(
            child: LocalModelPane(
              state: kit.workspace,
              onAutomation: opened.add,
            ),
          ),
        ],
      ),
    ),
  );
  await tester.pumpAndSettle();
  if (rows > 0) kit.fillEmpty(automation);
  return (kit, opened);
}

List<String> _acts(CoreKit kit) => [
  for (final (:name, args: _) in kit.core.calls)
    if (const {'load_model', 'pause_model', 'remove_model'}.contains(name))
      name.split('_').first,
];

String _title(WidgetTester tester) =>
    tester.widget<Text>(find.byKey(const Key('model status'))).data!;

Finder _in<T>(Finder what) =>
    find.descendant(of: find.byType(T), matching: what);

String? _line(WidgetTester tester) => tester
    .widgetList<Text>(_in<TableModelLine>(find.byType(Text)))
    .firstOrNull
    ?.data;

void main() {
  testWidgets('hiding a model offer interrupts the time it is seen', (
    tester,
  ) async {
    final kit = CoreKit()..model = modelAt(.missing);
    await kit.connected(rows: [namedRow(0)]);
    await showAlone(
      tester,
      Scaffold(
        body: Center(
          child: ModelOffer(
            state: kit.workspace,
            place: .table,
            text: 'Fill in',
            action: 'Set up',
            onAction: () {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('offer table')));
    var seen = 0;
    kit.workspace.localModel.offers.addListener(() => seen++);
    final change = tester.binding.handleAppLifecycleStateChanged;
    change(.inactive);
    change(.hidden);
    await tester.pump(ModelOffer.seenAfter);
    expect(seen, 0);
    change(.inactive);
    change(.resumed);
    await tester.pumpAndSettle();
    await tester.pump(ModelOffer.seenAfter);
    expect(seen, 1);
  }, variant: _mac);

  testWidgets('Settings and the Table offer the actions for each model state', (
    tester,
  ) async {
    const gigabyte = 1000000000;
    final (kit, _) = await _show(tester, modelAt(.missing));
    final seen = <BridgeModelStage>{};
    const cancel = {'Cancel': 'remove'};
    const retry = {'Try again': 'load'};
    const none = <String, String>{};
    for (final (model, calls, next) in [
      (modelAt(.missing), {'Download 3.0 GB': 'load'}, 'Download 3.0 GB'),
      (
        modelAt(.loading, loaded: 1200000000, secondsLeft: 240),
        {...cancel, 'Pause': 'pause'},
        'Pause',
      ),
      (
        modelAt(.paused, loaded: 1200000000),
        {...cancel, 'Resume': 'load'},
        'Resume',
      ),
      (modelAt(.checking), cancel, null),
      (
        modelAt(.interrupted, loaded: 1200000000),
        {...cancel, ...retry},
        'Try again',
      ),
      (
        modelAt(.noSpace, needs: 3 * gigabyte, has: gigabyte),
        retry,
        'Try again',
      ),
      (modelAt(.wrongFile), {'Download again': 'load'}, 'Download again'),
      (modelAt(.ready), none, null),
      (modelAt(.ready, update: 3 * gigabyte), {'Update': 'load'}, null),
      (modelAt(.removing), none, null),
      (modelAt(.tooLittleMemory, needs: 16 << 30, has: 8 << 30), none, null),
      (modelAt(.noGraphics), none, null),
    ]) {
      Future<void> stand() async {
        kit.core.calls.clear();
        kit.core.tellModel(model);
        await tester.pumpAndSettle();
      }

      await stand();
      final stage = kit.workspace.localModel.model!.stage;
      seen.add(stage);
      final facts = switch (stage) {
        .noSpace => ['3.0 GB', '1.0 GB'],
        .tooLittleMemory => ['16 GB', '8 GB'],
        .noGraphics => ['graphics'],
        .wrongFile => ['deleted', 'without opening'],
        .loading => ['1.2', '3.0 GB', '4 minutes'],
        .paused || .interrupted => ['1.2', 'kept'],
        .ready when calls.isNotEmpty => ['3.0 GB', 'Automations stay on'],
        _ => <String>[],
      };
      for (final fact in facts) {
        expect(_in<LocalModelPane>(find.textContaining(fact)), findsWidgets);
      }
      for (final MapEntry(key: button, value: call) in calls.entries) {
        await stand();
        await tap(tester, _in<LocalModelPane>(find.text(button)));
        expect(_acts(kit), [call]);
      }
      await stand();
      expect(
        _line(tester),
        stage == BridgeModelStage.ready ? isNull : isNotEmpty,
      );
      final button = _in<TableModelLine>(find.byType(SecondaryButton));
      expect(button, next == null ? findsNothing : findsOneWidget);
      if (next == null) continue;
      await tap(tester, _in<TableModelLine>(find.text(next)));
      expect(_acts(kit), [calls[next]]);
    }
    expect(seen, BridgeModelStage.values.toSet());
  }, variant: _mac);

  testWidgets('removing it names the Automations that use it', (tester) async {
    final (kit, opened) = await _show(tester, modelAt(.ready));
    await tap(tester, find.text('Sort new rows'));
    expect(opened, [kit.core.ask(.automations).automations.single.id]);
    await tap(tester, find.text('Remove…'));
    expectTextWith('“Sort new rows”');
    expectTextWith('stay empty');
    await tap(tester, find.text('Cancel'));
    expect(_acts(kit), isEmpty);
    await tapTexts(tester, ['Remove…', 'Remove']);
    expect(_acts(kit), ['remove']);
  });

  testWidgets('after ten stops it says so and can be tried again', (
    tester,
  ) async {
    final (kit, _) = await _show(tester, {
      ...modelAt(.ready),
      'fails': 'x',
    }, rows: 8);
    await tester.pumpAndSettle();
    expect(_title(tester), contains('stopping'));
    expect(_line(tester), contains('stopping'));
    kit.core.tellModel(modelAt(.loading, loaded: 1200000000));
    await tester.pumpAndSettle();
    expect(_title(tester), 'Downloading');
    expect(_line(tester), allOf(contains('1.2'), contains('3.0 GB')));
    expect(_in<TableModelLine>(find.text('Pause')), findsOneWidget);
    kit.core.tellModel(modelAt(.ready));
    await tester.pumpAndSettle();
    expect(_title(tester), contains('stopping'));
    kit.core.tellModel({'fails': null});
    await tap(tester, _in<TableModelLine>(find.text('Try again').first));
    expect(kit.workspace.localModel.keepsStopping, false);
    expect(kit.asks.where((ask) => ask.goesOn), isEmpty);
    expect(_title(tester), 'Ready');
  });
}
