import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/owned_subtree.dart';

void main() {
  testWidgets('a press or key meant for one owner does nothing once another '
      'took its place, even before that one is drawn', (tester) async {
    final owner = ValueNotifier('A');
    addTearDown(owner.dispose);
    final reached = <String>[];
    await tester.pumpWidget(
      MaterialApp(
        home: OwnedSubtree(
          owner: owner,
          builder: (shown) => TextButton(
            autofocus: true,
            onPressed: () => reached.add(owner.value),
            child: Text(shown),
          ),
        ),
      ),
    );
    await tester.pump();

    final press = await tester.press(find.text('A'));
    owner.value = 'B';
    await tester.idle();
    await press.up();
    expect(reached, isEmpty);

    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect(reached, ['B']);

    owner.value = 'C';
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect(reached, ['B']);

    await tester.pumpAndSettle();
    await tester.tap(find.text('C'));
    expect(reached, ['B', 'C']);
  });
}
