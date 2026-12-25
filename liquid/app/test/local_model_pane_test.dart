import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/local_model.dart';
import 'package:liquid/src/agent/local_model_pane.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/table_model_line.dart';
import 'package:liquid/src/workspace/local_model.dart';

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
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(.light),
      home: Scaffold(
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
  testWidgets('every state has its words and its buttons in Settings and at '
      'the Table', (tester) async {
    const gigabyte = 1000000000;
    final (kit, _) = await _show(tester, modelAt(.missing));
    final seen = <BridgeModelStage>{};
    for (final (model, title, text, calls, line, next) in [
      (
        modelAt(.missing),
        'On this Mac',
        'Not downloaded.',
        {'Download 3.0 GB': 'load'},
        'The local model is not downloaded',
        'Download 3.0 GB',
      ),
      (
        modelAt(.loading, loaded: 1200000000, secondsLeft: 240),
        'Downloading',
        '1.2 of 3.0 GB, about 4 minutes left',
        {'Pause': 'pause', 'Cancel': 'remove'},
        'Local model, 1.2 of 3.0 GB, then it starts',
        'Pause',
      ),
      (
        modelAt(.paused, loaded: 1200000000),
        'Paused',
        '1.2 of 3.0 GB are kept.',
        {'Resume': 'load', 'Cancel': 'remove'},
        'Local model paused, 1.2 of 3.0 GB',
        'Resume',
      ),
      (
        modelAt(.checking),
        'Checking',
        'Liquid checks the file and tries the model once on this Mac.',
        {'Cancel': 'remove'},
        'Checking the local model, then it starts',
        null,
      ),
      (
        modelAt(.waitsForMemory),
        'Waits for free memory',
        'Other programs use the memory of this Mac now. The local model goes '
            'on by itself once they need less.',
        <String, String>{},
        'The local model waits for free memory',
        null,
      ),
      (
        modelAt(.interrupted, loaded: 1200000000),
        'Download stopped',
        'The connection broke off. 1.2 of 3.0 GB are kept.',
        {'Try again': 'load', 'Cancel': 'remove'},
        'Download of the local model stopped',
        'Try again',
      ),
      (
        modelAt(.noSpace, needs: 3 * gigabyte, has: gigabyte),
        'Not enough space',
        'It needs 3.0 GB, and 1.0 GB are free on this Mac.',
        {'Try again': 'load'},
        'The local model needs 3.0 GB, and 1.0 GB are free',
        'Try again',
      ),
      (
        modelAt(.wrongFile),
        'The file was not the right one',
        'It differs from the one Liquid expects. Liquid deleted it without '
            'opening it.',
        {'Download again': 'load'},
        'The local model’s file was not the right one',
        'Download again',
      ),
      (
        modelAt(.ready),
        'Ready',
        'About 1 second for each row.',
        <String, String>{},
        null,
        null,
      ),
      (
        modelAt(.ready, update: 3 * gigabyte),
        'Ready, update available',
        '3.0 GB. It may sort differently. Your Automations stay on.',
        {'Update': 'load'},
        null,
        null,
      ),
      (
        modelAt(.removing),
        'Removing',
        'This frees 3.0 GB.',
        <String, String>{},
        'Removing the local model',
        null,
      ),
      (
        modelAt(.tooLittleMemory, needs: 16 << 30, has: 8 << 30),
        'Not possible on this Mac',
        'The local model needs 16 GB of memory. This Mac has 8 GB. You can '
            'use it on another computer; its values appear here too.',
        <String, String>{},
        'The local model cannot run on this Mac',
        null,
      ),
      (
        modelAt(.noGraphics),
        'Not possible on this Mac',
        'It has no graphics chip the model can use. Each row would take 20 '
            'seconds or more. You can use it on another computer; its values '
            'appear here too.',
        <String, String>{},
        'The local model cannot run on this Mac',
        null,
      ),
    ]) {
      Future<void> stand() async {
        kit.core.calls.clear();
        kit.core.tellModel(model);
        await tester.pumpAndSettle();
      }

      await stand();
      seen.add(kit.workspace.localModel.model!.stage);
      expect(_title(tester), title);
      expect(find.text(text), findsOneWidget);
      for (final MapEntry(key: button, value: call) in calls.entries) {
        await stand();
        await tap(tester, _in<LocalModelPane>(find.text(button)));
        expect(_acts(kit), [call]);
      }
      await stand();
      expect(_line(tester), line);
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
    expect(
      find.textContaining('“Sort new rows” uses it. New rows then stay empty'),
      findsOneWidget,
    );
    await tap(tester, find.text('Cancel'));
    expect(_acts(kit), isEmpty);
    await tap(tester, find.text('Remove…'));
    await tap(tester, find.text('Remove'));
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
    expect(_title(tester), 'The model keeps stopping');
    expect(_line(tester), 'The local model keeps stopping');
    kit.core.tellModel(modelAt(.loading, loaded: 1200000000));
    await tester.pumpAndSettle();
    expect(_title(tester), 'Downloading');
    expect(_line(tester), 'Local model, 1.2 of 3.0 GB, then it starts');
    expect(_in<TableModelLine>(find.text('Pause')), findsOneWidget);
    kit.core.tellModel(modelAt(.ready));
    await tester.pumpAndSettle();
    expect(_title(tester), 'The model keeps stopping');
    kit.core.tellModel({'fails': null});
    await tap(tester, _in<TableModelLine>(find.text('Try again').first));
    expect(kit.workspace.localModel.keepsStopping, false);
    expect(kit.asks.where((ask) => ask.goesOn), isEmpty);
    expect(_title(tester), 'Ready');
  });

  testWidgets('it fits a narrow window', (tester) async {
    final (kit, _) = await _show(
      tester,
      modelAt(.loading, loaded: 1200000000, secondsLeft: 240),
      width: 360,
    );
    expect(tester.takeException(), null);
    kit.core.tellModel(modelAt(.interrupted, loaded: 1200000000));
    await tester.pumpAndSettle();
    expect(tester.takeException(), null);
  });

  testWidgets('Settings has the page only with a model', (tester) async {
    await CoreKit().show(tester, const []);
    await tap(tester, find.byTooltip('Settings'));
    expect(find.text('Local model'), findsNothing);
    await tester.pumpWidget(const SizedBox());
    final kit = CoreKit()..model = modelAt(.missing);
    await kit.show(tester, const []);
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, find.text('Local model'));
    expect(_title(tester), isNotEmpty);
  });
}
