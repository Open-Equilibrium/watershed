import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/notifications/notification_gate.dart';

void main() {
  late List<String> told;
  late NotificationGate gate;

  setUp(() {
    told = [];
    gate = NotificationGate((thread, kind) => told.add('${kind.name} $thread'));
    addTearDown(gate.dispose);
  });

  ThreadObservation done(int at, {bool wake = false}) =>
      ThreadObservation(finishedMs: at, backgroundWake: wake);

  ThreadObservation asks(String attention, [String? request]) =>
      ThreadObservation(attention: attention, request: request);

  const working = ThreadObservation();

  test('what a thread first shows never notifies, and each end does once', () {
    gate
      ..observe('one', done(1))
      ..observe('one', working)
      ..observe('one', done(1));
    expect(told, isEmpty);
    gate
      ..observe('one', done(2))
      ..observe('one', done(2));
    expect(told, ['completion one']);
  });

  test('a failure without a request notifies once per run', () {
    gate
      ..observe('one', working)
      ..observe('one', asks('failed:run-1'))
      ..observe('one', asks('failed:run-1'))
      ..observe('one', asks('failed:run-2'));
    expect(told, ['input one', 'input one']);
    gate
      ..observe('two', working)
      ..observe('two', asks('approval:r1', 'r1'))
      ..observe('two', asks('input:r2', 'r2'))
      ..observe('two', asks('approval:r1', 'r1'));
    expect(told.skip(2), ['input two', 'input two']);
  });

  testWidgets('an answer to a background wake waits for a follow-up run', (
    tester,
  ) async {
    gate
      ..observe('one', working)
      ..observe('one', done(1, wake: true));
    await tester.pump(const Duration(seconds: 4));
    gate.observe('one', working);
    await tester.pump(const Duration(seconds: 5));
    expect(told, isEmpty);

    gate.observe('one', done(2, wake: true));
    await tester.pump(const Duration(seconds: 4));
    gate.pause();
    await tester.pump(const Duration(seconds: 5));
    expect(told, isEmpty);
    gate.observe('one', done(2, wake: true));
    await tester.pump(backgroundWakePause);
    expect(told, ['completion one']);
  });

  test('a thread that left the list starts over', () {
    gate
      ..observe('one', working)
      ..retain({})
      ..observe('one', done(3));
    expect(told, isEmpty);
  });
}
