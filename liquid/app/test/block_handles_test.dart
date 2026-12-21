import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/section_block.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  List<BridgeView> views() => kit.fake.views[kit.page]!;

  Future<void> section(
    WidgetTester tester, [
    Part last = const CodePart('x'),
  ]) => kit.show(tester, [
    const TextPart('Plan'),
    const TextPart('Five days in Lisbon'),
    last,
    const TextPart('Ideas'),
  ]);

  Finder handle(BridgeView view) => find.byKey(Key('handle ${view.id}'));

  Finder text(int index) => find.byType(SectionBlock).at(index);

  TestGesture? pointer;

  Future<TestGesture> hover(WidgetTester tester, Finder finder) async {
    var mouse = pointer;
    if (mouse == null) {
      mouse = pointer = await tester.createGesture(
        kind: PointerDeviceKind.mouse,
      );
      await mouse.addPointer(location: tester.getCenter(finder));
      addTearDown(() async {
        await mouse!.removePointer();
        pointer = null;
      });
    } else {
      await mouse.moveTo(tester.getCenter(finder));
    }
    await tester.pumpAndSettle();
    return mouse;
  }

  Finder slot(BridgeView view) => find.byKey(ValueKey(view.id));

  Future<TestGesture> reach(WidgetTester tester, BridgeView view) async {
    final mouse = await hover(tester, slot(view));
    await mouse.moveTo(tester.getCenter(handle(view)));
    await tester.pumpAndSettle();
    return mouse;
  }

  Future<void> dragTo(WidgetTester tester, BridgeView view, Offset to) async {
    final mouse = await reach(tester, view);
    await mouse.down(tester.getCenter(handle(view)));
    await mouse.moveBy(const Offset(0, -20));
    await tester.pump();
    await mouse.moveTo(to);
    await tester.pump();
    await mouse.up();
    await tester.pumpAndSettle();
  }

  Future<void> chord(WidgetTester tester, LogicalKeyboardKey key) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(key);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
  }

  Future<void> select(WidgetTester tester, BridgeView view) async {
    await reach(tester, view);
    await tap(tester, handle(view));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
  }

  List<String> order() => [for (final view in views()) view.id];

  testWidgets('dragging the handle moves the Block between others in Page '
      'order', (tester) async {
    await section(tester);
    final [plan, days, code, ideas] = views();
    await dragTo(
      tester,
      code,
      tester.getRect(text(0)).topCenter + const Offset(0, 2),
    );
    expect(order(), [code.id, plan.id, days.id, ideas.id]);
  });

  testWidgets('the handle opens the Block menu, whose Arrange starts with '
      'that Block selected', (tester) async {
    await section(tester);
    final code = views()[2];
    await reach(tester, code);
    await tap(tester, handle(code));
    await tap(tester, find.text('Arrange').last);
    expectOne(find.byKey(const Key('arrange bar')));
    expectOne(find.text('12 of 12'));
  });

  testWidgets('Block history opens History for that Block only', (
    tester,
  ) async {
    await section(tester);
    final code = views()[2];
    await reach(tester, code);
    await tap(tester, handle(code));
    await tap(tester, find.byKey(const Key('block history')));
    expect(find.byKey(const Key('history')), findsOneWidget);
    expect(
      kit.fake.historyAsked.any((asked) => asked.block == code.block),
      isTrue,
    );
    expect(find.byKey(const Key('filter block')), findsOneWidget);
    await tester.tap(find.byKey(const Key('filter block')));
    await tester.pumpAndSettle();
    expect(kit.fake.historyAsked.last.block, isNull);
  });

  testWidgets('⌘⇧↑↓ move a selected Block past a whole Section; ⌫ removes '
      'the Block', (tester) async {
    await section(tester);
    final [plan, days, code, ideas] = views();
    await select(tester, code);
    await chord(tester, LogicalKeyboardKey.arrowDown);
    expect(order(), [plan.id, days.id, ideas.id, code.id]);
    await chord(tester, LogicalKeyboardKey.arrowUp);
    expect(order(), [plan.id, days.id, code.id, ideas.id]);
    await key(tester, LogicalKeyboardKey.backspace);
    expect(order(), [plan.id, days.id, ideas.id]);
  });

  testWidgets('the handle stays while the pointer moves to it, slanted or '
      'straight', (tester) async {
    await section(tester, const CodePart('one\ntwo\nthree\nfour\nfive'));
    final view = views()[2];
    final block = tester.getRect(find.byKey(Key('flow ${view.id}')));
    final mouse = await hover(tester, slot(view));
    final target = tester.getCenter(handle(view));

    for (final from in [
      block.bottomLeft + const Offset(6, -4),
      Offset(block.left + 6, target.dy),
    ]) {
      await mouse.moveTo(from);
      await tester.pumpAndSettle();
      for (var step = 1; step <= 20; step++) {
        await mouse.moveTo(Offset.lerp(from, target, step / 20)!);
        await tester.pumpAndSettle();
        expect(handle(view), findsOneWidget, reason: 'step $step from $from');
      }
    }

    await mouse.moveTo(block.topLeft - const Offset(60, 0));
    await tester.pumpAndSettle();
    expect(handle(view), findsNothing);
  });
}
