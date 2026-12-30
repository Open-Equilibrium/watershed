import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/backend.dart';

void main() {
  test('leaving a followed list stops it on the host', () async {
    final source = StreamController<int>();
    var stops = 0;
    final heard = <int>[];
    final following = stopOnCancel(
      source.stream,
      () async => stops++,
    ).listen(heard.add);
    source.add(1);
    await pumpEventQueue();
    await following.cancel();
    expect(heard, [1]);
    expect(stops, 1);
    expect(source.hasListener, isFalse);
  });

  test('a list the host ended for a newer reading does not stop that '
      'reading', () async {
    final source = StreamController<int>();
    var stops = 0;
    var done = false;
    final following = stopOnCancel(
      source.stream,
      () async => stops++,
    ).listen(null, onDone: () => done = true);
    await source.close();
    await pumpEventQueue();
    expect(done, isTrue);
    await following.cancel();
    expect(stops, 0);
  });
}
