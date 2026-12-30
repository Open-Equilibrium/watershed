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
}
