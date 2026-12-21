import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/pending_setup.dart';

void main() {
  test(
    'a list edit lands on the list that was accepted, not the shown one',
    () {
      for (final (now, before, after, result) in [
        (['a', 'b'], ['a', 'b'], ['b'], ['b']),
        (['a', 'b', 'c'], ['b', 'c'], ['c'], ['a', 'c']),
        (['a', 'b'], ['a', 'b', 'x'], ['a', 'b', 'x', 'y'], ['a', 'b', 'y']),
        (['a', 'b'], ['x', 'b'], ['y', 'b'], ['y', 'b']),
        (['a', 'b'], ['a', 'x'], ['a'], ['a']),
        (['a', 'b'], ['a', 'b', 'x'], ['a', 'b'], ['a', 'b']),
        (['a', 'a'], ['a', 'a'], ['a'], ['a']),
      ]) {
        expect(merged(now, before, after), result, reason: '$before → $after');
      }
    },
  );
}
