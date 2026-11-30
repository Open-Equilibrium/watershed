import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';

void main() {
  test('a custom colour is kept per tool and comes back after a restart', () {
    final before = BoardTools()..customInks[BoardTool.pen] = '#123456';
    final after = BoardTools()..restore(before.toJson());
    expect(after.customInks, {BoardTool.pen: '#123456'});
  });
}
