import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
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

Future<void> _turn(WidgetTester tester, CoreKit kit, {bool last = false}) {
  final held = kit.core.holds.remove('work_on_next')!;
  if (!last) kit.core.holds['work_on_next'] = Completer();
  held.complete();
  return tester.pump();
}

const _mac = TargetPlatformVariant({.macOS});

void main() {
  testWidgets('a few new rows are filled in without asking', (tester) async {
    final kit = await _open(tester);
    await _add(tester, kit, 2);
    expect(_confirmed(kit), [(2, 0)]);
    await tester.pump();
    expect(kit.asks, isEmpty);
    expect([kit.categoryOf('r0'), kit.categoryOf('r1')], ['home', 'home']);
    expect(kit.workspace.localModel.progressOn(kit.table), null);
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

  testWidgets('a run counts its rows and ends when a person stops it', (
    tester,
  ) async {
    final kit = await _open(tester, rows: 3);
    final local = kit.workspace.localModel;
    final automation = kit.automate(sorting(kit));
    await tester.pump();
    kit.core.holds['work_on_next'] = Completer();
    kit.fillEmpty(automation);
    await tester.pump();
    final table = kit.table;
    expect(local.progressOn(table), (
      automation: automation,
      done: 0,
      total: 3,
    ));
    expect(local.progressOn('other'), null);
    await _turn(tester, kit);
    expect(local.progressOn(table), (
      automation: automation,
      done: 1,
      total: 3,
    ));
    await local.stop(automation);
    await tester.pump();
    expect(_confirmed(kit), [(0, 2)]);
    expect(kit.called('cancel_model'), 1);
    expect(local.progressOn(table), null);
    await _turn(tester, kit, last: true);
    final chosen = [for (var at = 0; at < 3; at++) kit.categoryOf('r$at')];
    expect(chosen.nonNulls, ['home']);
  });

  testWidgets('waiting rows go on or end as soon as their Automation says so', (
    tester,
  ) async {
    for (final deleted in [false, true]) {
      final kit = await _open(tester, rows: 3);
      final automation = kit.automate(sorting(kit));
      await tester.pump();
      kit.core.holds['work_on_next'] = Completer();
      kit.fillEmpty(automation);
      await tester.pump();
      kit.change(mutation(.setAutomationOn, automation: automation, on: false));
      await _turn(tester, kit, last: true);
      await tester.pump();
      List<String> chosen() => [
        for (var at = 0; at < 3; at++) ?kit.categoryOf('r$at'),
      ];
      final before = chosen().length;
      expect(before, lessThan(3));
      kit.change(
        deleted
            ? mutation(.removeAutomation, automation: automation)
            : mutation(.setAutomationOn, automation: automation, on: true),
      );
      await tester.pump();
      await tester.pump();
      expect(chosen(), hasLength(deleted ? before : 3));
      expect(kit.asks, isEmpty);
      for (var at = 0; at < 3; at++) {
        expect(kit.row('r$at').marks.map((mark) => mark.state), [
          if (!deleted || at < before) BridgeMarkState.filled,
        ]);
      }
    }
  });

  testWidgets('ten stops in a row end the work until a person tries again', (
    tester,
  ) async {
    final kit = await _open(tester, rows: 9);
    final local = kit.workspace.localModel;
    final automation = kit.automate(sorting(kit));
    await tester.pump();
    kit.core.calls.clear();
    kit.core.tellModel({
      'next': [...List.filled(9, 'x'), null, ...List.filled(10, 'x')],
    });
    kit.fillEmpty(automation);
    await tester.pump();
    await tester.pump();
    expect(local.keepsStopping, true);
    expect(kit.called('work_on_next'), 20);
    await tester.pump(const Duration(minutes: 1));
    expect(kit.called('work_on_next'), 20);
    expect(kit.asks.where((ask) => ask.goesOn), isNotEmpty);
    local.tryAgain();
    await tester.pump();
    await tester.pump();
    expect(local.keepsStopping, false);
    expect(kit.asks.where((ask) => ask.goesOn), isEmpty);
  });

  testWidgets('a failed row holds up no other and is tried again on request', (
    tester,
  ) async {
    final kit = await _open(tester, rows: 2);
    final local = kit.workspace.localModel;
    final automation = kit.automate(sorting(kit));
    await tester.pump();
    kit.core.tellModel({'next': List.filled(5, 'x')});
    kit.fillEmpty(automation);
    await tester.pump();
    await tester.pump();
    final failed = local.failedOn(kit.table);
    expect(failed.single.failed, 'x');
    expect(local.progressOn(kit.table), null);
    expect(kit.asks, hasLength(1));
    await local.retry(failed);
    await tester.pump();
    await tester.pump();
    expect(local.failedOn(kit.table), isEmpty);
    expect(kit.asks, isEmpty);
    expect([kit.categoryOf('r0'), kit.categoryOf('r1')], ['home', 'home']);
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
