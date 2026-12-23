import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/local_model.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/local_model.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';
import 'fill_kit.dart';

Future<(FakeWorkspace, WorkspaceState)> _open(
  WidgetTester tester, {
  BridgeModelStage? stage = .ready,
  Map<String, String> device = const {},
}) async {
  final fake = FakeWorkspace()
    ..device.addAll(device)
    ..model = stage == null ? null : localModelAt(stage);
  final state = WorkspaceState(fake);
  addTearDown(state.dispose);
  await state.start();
  await tester.pump();
  return (fake, state);
}

const _mac = TargetPlatformVariant({TargetPlatform.macOS});

void main() {
  testWidgets('a few new rows are filled in without asking', (tester) async {
    final (fake, state) = await _open(tester);
    fake.setAsks([asked('1'), asked('2')]);
    await tester.pump(LocalModelState.burst);
    await tester.pump();
    expect(fake.modelCalls, ['confirm 2']);
    await tester.pump();
    expect(fake.askList, isEmpty);
    expect(state.localModel.progressOn('t'), null);
  });

  testWidgets('more than five new rows ask first and the rest stays empty', (
    tester,
  ) async {
    final (fake, state) = await _open(tester);
    fake.setAsks([for (var at = 0; at < 6; at++) asked('$at')]);
    await tester.pump(LocalModelState.burst);
    await tester.pump();
    expect(fake.modelCalls, isEmpty);
    expect(state.localModel.asking.value!.rows, hasLength(6));
    state.localModel.asking.value!.answer(5);
    await tester.pump();
    expect(fake.modelCalls, ['confirm 5', 'decline 1']);
  });

  testWidgets('a run counts its rows and ends when a person stops it', (
    tester,
  ) async {
    final (fake, state) = await _open(tester);
    final local = state.localModel;
    fake.modelGate = Completer();
    fake.setAsks([
      for (var at = 0; at < 3; at++) asked('$at', confirmed: true),
    ]);
    await tester.pump();
    expect(local.progressOn('t'), (automation: 'a1', done: 0, total: 3));
    expect(local.progressOn('other'), null);
    fake.setAsks([...fake.askList.skip(1)]);
    await tester.pump();
    expect(local.progressOn('t'), (automation: 'a1', done: 1, total: 3));
    await local.stop('a1');
    await tester.pump();
    expect(fake.modelCalls, ['decline 2', 'cancel']);
    expect(local.progressOn('t'), null);
    fake.modelGate!.complete();
    await tester.pump();
  });

  testWidgets('ten stops in a row end the work until a person tries again', (
    tester,
  ) async {
    final (fake, state) = await _open(tester);
    const stopped = BridgeModelTurn(kind: .stopped, ran: [], reason: 'x');
    const done = BridgeModelTurn(kind: .done, ran: []);
    fake.turns.addAll([
      ...List.filled(9, stopped),
      done,
      ...List.filled(10, stopped),
    ]);
    fake.setAsks([asked('1', confirmed: true)]);
    await tester.pump();
    await tester.pump();
    expect(state.localModel.keepsStopping, true);
    expect(fake.turns, isEmpty);
    expect(fake.askList, hasLength(1));
    state.localModel.tryAgain();
    await tester.pump();
    await tester.pump();
    expect(state.localModel.keepsStopping, false);
    expect(fake.askList, isEmpty);
  });

  testWidgets('a failed row holds up no other and is tried again on request', (
    tester,
  ) async {
    final (fake, state) = await _open(tester);
    final local = state.localModel;
    fake.setAsks([
      asked('1', confirmed: true, failed: 'x'),
      asked('2', confirmed: true),
    ]);
    await tester.pump();
    await tester.pump();
    final failed = local.failedOn('t');
    expect([for (final row in failed) row.row], ['1']);
    expect(local.progressOn('t'), null);
    expect(fake.askList, hasLength(1));
    await local.retry(failed);
    await tester.pump();
    await tester.pump();
    expect(local.failedOn('t'), isEmpty);
    expect(fake.askList, isEmpty);
  });

  testWidgets('an offer goes after two days without a click', (tester) async {
    addTearDown(() => ModelOffers.now = DateTime.now);
    final (fake, state) = await _open(tester, stage: .missing);
    var offers = state.localModel.offers;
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
    final (_, again) = await _open(
      tester,
      stage: .missing,
      device: fake.device,
    );
    offers = again.localModel.offers;
    expect(offers.allows(.table), false);
    expect(offers.allows(.automation), true);
  }, variant: _mac);

  testWidgets('hiding both places ends all offers and says so once', (
    tester,
  ) async {
    final (_, state) = await _open(tester, stage: .missing);
    final told = <String>[];
    state.notify = (NoticeLevel level, String text, {undo, open}) =>
        told.add(text);
    final offers = state.localModel.offers..hide(.table);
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
    final (fake, state) = await _open(tester, stage: .missing);
    final offers = state.localModel.offers;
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
    await state.localModel.load();
    expect(fake.modelCalls, ['load']);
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
      final (_, state) = await _open(tester, stage: stage);
      expect(state.localModel.offers.allows(.table), false);
    }
  }, variant: const TargetPlatformVariant({.macOS, .iOS}));
}
