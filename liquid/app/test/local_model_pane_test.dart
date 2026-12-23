import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/local_model.dart';
import 'package:liquid/src/agent/local_model_pane.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';
import 'fill_kit.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

const _mac = TargetPlatformVariant({TargetPlatform.macOS});

Future<(FakeWorkspace, WorkspaceState, List<String>)> _show(
  WidgetTester tester,
  BridgeLocalModel model, {
  double width = 900,
}) async {
  await tester.binding.setSurfaceSize(Size(width, 900));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final fake = FakeWorkspace()..model = model;
  fake.automations.add(filling('t'));
  final state = WorkspaceState(fake);
  addTearDown(state.dispose);
  await state.start();
  final opened = <String>[];
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(Brightness.light),
      home: Scaffold(
        body: LocalModelPane(state: state, onAutomation: opened.add),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return (fake, state, opened);
}

String _title(WidgetTester tester) =>
    tester.widget<Text>(find.byKey(const Key('model status'))).data!;

void main() {
  testWidgets('every state has its words and its buttons', (tester) async {
    const gigabyte = 1000000000;
    final (fake, _, _) = await _show(tester, localModelAt(.missing));
    for (final (model, title, text, calls) in [
      (
        localModelAt(.missing),
        'On this Mac',
        'Not downloaded.',
        {'Download 3.0 GB': 'load'},
      ),
      (
        localModelAt(.loading, loaded: 1200000000, secondsLeft: 240),
        'Downloading',
        '1.2 of 3.0 GB, about 4 minutes left',
        {'Pause': 'pause', 'Cancel': 'remove'},
      ),
      (
        localModelAt(.paused, loaded: 1200000000),
        'Paused',
        '1.2 of 3.0 GB are kept.',
        {'Resume': 'load', 'Cancel': 'remove'},
      ),
      (
        localModelAt(.checking),
        'Checking',
        'Liquid checks the file and tries the model once on this Mac.',
        {'Cancel': 'remove'},
      ),
      (
        localModelAt(.interrupted, loaded: 1200000000),
        'Download stopped',
        'The connection broke off. 1.2 of 3.0 GB are kept.',
        {'Try again': 'load', 'Cancel': 'remove'},
      ),
      (
        localModelAt(.noSpace, needs: 3 * gigabyte, has: gigabyte),
        'Not enough space',
        'It needs 3.0 GB, and 1.0 GB are free on this Mac.',
        {'Try again': 'load'},
      ),
      (
        localModelAt(.wrongFile),
        'The file was not the right one',
        'It differs from the one Liquid expects. Liquid deleted it without '
            'opening it.',
        {'Download again': 'load'},
      ),
      (
        localModelAt(.ready),
        'Ready',
        'About 1 second for each row.',
        <String, String>{},
      ),
      (
        localModelAt(.ready, update: 3 * gigabyte),
        'Ready, update available',
        '3.0 GB. It may sort differently. Your Automations stay on.',
        {'Update': 'load'},
      ),
      (
        localModelAt(.removing),
        'Removing',
        'This frees 3.0 GB.',
        <String, String>{},
      ),
      (
        localModelAt(.tooLittleMemory, needs: 16 << 30, has: 8 << 30),
        'Not possible on this Mac',
        'The local model needs 16 GB of memory. This Mac has 8 GB. You can '
            'use it on another computer; its values appear here too.',
        <String, String>{},
      ),
    ]) {
      fake.setModel(model);
      await tester.pumpAndSettle();
      expect(_title(tester), title);
      expect(find.text(text), findsOneWidget);
      for (final MapEntry(key: button, value: call) in calls.entries) {
        fake.modelCalls.clear();
        await tap(tester, find.text(button));
        expect(fake.modelCalls, [call]);
      }
    }
  }, variant: _mac);

  testWidgets('removing it names the Automations that use it', (tester) async {
    final (fake, _, opened) = await _show(tester, localModelAt(.ready));
    await tap(tester, find.text('Sort new rows'));
    expect(opened, ['a1']);
    await tap(tester, find.text('Remove…'));
    expect(
      find.textContaining('“Sort new rows” uses it. New rows then stay empty'),
      findsOneWidget,
    );
    await tap(tester, find.text('Cancel'));
    expect(fake.modelCalls, isEmpty);
    await tap(tester, find.text('Remove…'));
    await tap(tester, find.text('Remove'));
    expect(fake.modelCalls, ['remove']);
  });

  testWidgets('after ten stops it says so and can be tried again', (
    tester,
  ) async {
    final (fake, state, _) = await _show(tester, localModelAt(.ready));
    const stopped = BridgeModelTurn(kind: .stopped, ran: []);
    fake.turns.addAll(List.filled(10, stopped));
    fake.setAsks([asked('1', confirmed: true)]);
    await tester.pumpAndSettle();
    expect(_title(tester), 'The model keeps stopping');
    await tap(tester, find.text('Try again'));
    expect(state.localModel.keepsStopping, false);
    expect(fake.askList, isEmpty);
    expect(_title(tester), 'Ready');
  });

  testWidgets('it fits a narrow window', (tester) async {
    final (fake, _, _) = await _show(
      tester,
      localModelAt(.loading, loaded: 1200000000, secondsLeft: 240),
      width: 360,
    );
    expect(tester.takeException(), null);
    fake.setModel(localModelAt(.interrupted, loaded: 1200000000));
    await tester.pumpAndSettle();
    expect(tester.takeException(), null);
  });

  testWidgets('Settings has the page only with a model', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const []);
    await tap(tester, find.byTooltip('Settings'));
    expect(find.text('Local model'), findsNothing);
    kit.fake.setModel(localModelAt(.missing));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Local model'));
    expect(_title(tester), isNotEmpty);
  });
}
