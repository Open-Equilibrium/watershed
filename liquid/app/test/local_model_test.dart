import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/local_model.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/local_model.dart';

import 'core_kit.dart';
import 'fill_kit.dart';

Future<CoreKit> _open(
  WidgetTester tester, {
  BridgeModelStage? stage = .ready,
  Map<String, String> device = const {},
  int rows = 0,
}) async {
  final kit = CoreKit()..model = stage == null ? null : modelAt(stage);
  await kit.connected(
    device: device,
    rows: [for (var at = 0; at < rows; at++) namedRow(at)],
  );
  await tester.pump();
  return kit;
}

Future<String> _add(WidgetTester tester, CoreKit kit, int rows) async {
  final automation = kit.automate(sorting(kit));
  kit.addRows(kit.table, [for (var at = 0; at < rows; at++) namedRow(at)]);
  await tester.pump(LocalModelState.burst);
  await tester.pump();
  return automation;
}

List<(int, int)> _confirmed(CoreKit kit) => [
  for (final {
        'confirmed': List<String> confirmed,
        'declined': List<String> declined,
      }
      in kit.core.called('confirm_asks'))
    (confirmed.length, declined.length),
];

const _mac = TargetPlatformVariant({.macOS});

void main() {
  testWidgets('a few new rows are filled in without asking', (tester) async {
    final kit = await _open(tester);
    await _add(tester, kit, 2);
    expect(_confirmed(kit), [(2, 0)]);
  });

  testWidgets('ten stops in a row end the work, and Stop cancels the model', (
    tester,
  ) async {
    final kit = await _open(tester, rows: 9);
    final local = kit.workspace.localModel;
    final automation = kit.automate(sorting(kit));
    await tester.pump();
    kit.core.tellModel({
      'next': [...List.filled(9, 'x'), null, ...List.filled(10, 'x')],
    });
    kit.fillEmpty(automation);
    await tester.pump();
    await tester.pump();
    expect(local.keepsStopping, true);
    await local.stop(automation);
    expect(kit.called('cancel_model'), 1);
  });

  testWidgets('retry confirms the failed rows', (tester) async {
    final kit = await _open(tester, rows: 1);
    final local = kit.workspace.localModel;
    final automation = kit.automate(sorting(kit));
    await tester.pump();
    kit.core.tellModel({'next': List.filled(5, 'x')});
    kit.fillEmpty(automation);
    await tester.pump();
    await tester.pump();
    await local.retry(local.failedOn(kit.table));
    await tester.pump();
    await tester.pump();
    expect(_confirmed(kit).last, (1, 0));
  });

  testWidgets('more than five new rows ask first and the rest stays empty', (
    tester,
  ) async {
    final kit = await _open(tester);
    await _add(tester, kit, 6);
    expect(_confirmed(kit), isEmpty);
    final asking = kit.workspace.localModel.asking;
    expect(asking.value!.rows, hasLength(6));
    asking.value!.answer(5);
    await tester.pump();
    expect(_confirmed(kit), [(5, 1)]);
    await tester.pump();
    final chosen = [for (var at = 0; at < 6; at++) kit.categoryOf('r$at')];
    expect(chosen.nonNulls, List.filled(5, 'home'));
  });

  testWidgets('Revert says how many values were changed since and stay', (
    tester,
  ) async {
    for (final (changed, said) in [
      (0, 'Reverted.'),
      (1, 'Reverted. 1 value was changed since and stays.'),
      (2, 'Reverted. 2 values were changed since and stay.'),
    ]) {
      final kit = await _open(tester, rows: 4);
      final told = <String>[];
      kit.workspace.notify = (
        NoticeLevel level,
        String text, {
        undo,
        open,
        openLabel,
        until,
      }) => told.add('${level.name}: $text');
      kit.fillEmpty(kit.automate(sorting(kit)));
      await tester.pump();
      await tester.pump();
      final run = kit.core.entries().first;
      for (var at = 0; at < changed; at++) {
        kit.change(
          mutation(
            .setCell,
            block: kit.table,
            row: kit.id('r$at'),
            field: kit.id('category'),
            cell: cell(.select, text: kit.id('food')),
          ),
        );
      }
      await kit.workspace.revertChanges(run.actions);
      await tester.pump();
      expect(told, ['info: $said']);
      expect(
        [for (var at = 0; at < 4; at++) kit.categoryOf('r$at')],
        [for (var at = 0; at < 4; at++) at < changed ? 'food' : null],
      );
    }
  });

  testWidgets('an offer goes after two days without a click', (tester) async {
    addTearDown(() => ModelOffers.now = DateTime.now);
    final kit = await _open(tester, stage: .missing);
    var offers = kit.workspace.localModel.offers;
    for (final day in [1, 1, 2]) {
      ModelOffers.now = () => DateTime(2026, 12, day);
      expect(offers.allows(.table), true);
      offers.seen(.table);
      expect(offers.allows(.table), true);
    }
    ModelOffers.now = () => DateTime(2026, 12, 3);
    expect(offers.allows(.table), false);
    expect(offers.allows(.automation), true);
    await tester.pump();
    final again = await _open(
      tester,
      stage: .missing,
      device: {'model offers': kit.core.remembered('model offers')!},
    );
    offers = again.workspace.localModel.offers;
    expect(offers.allows(.table), false);
    expect(offers.allows(.automation), true);
  }, variant: _mac);

  testWidgets('hiding both places ends all offers and says so once', (
    tester,
  ) async {
    final kit = await _open(tester, stage: .missing);
    final told = <String>[];
    kit.workspace.notify = (
      NoticeLevel level,
      String text, {
      undo,
      open,
      openLabel,
      until,
    }) => told.add(text);
    final offers = kit.workspace.localModel.offers..hide(.table);
    expect(offers.allows(.table), false);
    expect(told, isEmpty);
    offers
      ..hide(.automation)
      ..hide(.automation);
    expect(told, [
      'No more offers for the local model. You find it in Settings.',
    ]);
  }, variant: _mac);

  testWidgets('one offer shows at a time and none after a download', (
    tester,
  ) async {
    final kit = await _open(tester, stage: .missing);
    final offers = kit.workspace.localModel.offers;
    final (first, second, editor) = (Object(), Object(), Object());
    offers
      ..claim(first, .table)
      ..claim(second, .table);
    expect(offers.shows(first, .table), true);
    expect(offers.shows(second, .table), false);
    offers.claim(editor, .automation);
    expect(offers.shows(first, .table), false);
    expect(offers.shows(editor, .automation), true);
    offers.release(editor);
    expect(offers.shows(first, .table), true);
    await kit.workspace.localModel.load();
    await tester.pump();
    expect(kit.workspace.localModel.model!.stage, BridgeModelStage.loading);
    expect(offers.shows(first, .table), false);
  }, variant: _mac);

  testWidgets('a phone, an unfit computer and no model get no offer', (
    tester,
  ) async {
    for (final stage in [
      null,
      BridgeModelStage.tooLittleMemory,
      BridgeModelStage.ready,
      if (defaultTargetPlatform == .iOS) BridgeModelStage.missing,
    ]) {
      final kit = await _open(tester, stage: stage);
      expect(kit.workspace.localModel.offers.allows(.table), false);
    }
  }, variant: const TargetPlatformVariant({.macOS, .iOS}));
}
