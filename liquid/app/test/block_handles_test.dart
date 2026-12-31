import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/section_block.dart';
import 'package:liquid/src/rust/api/history.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

void main() {
  final kit = CoreKit();

  List<BridgeView> views() => kit.views;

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
      mouse = pointer = await tester.createGesture(kind: .mouse);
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
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(key);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
  }

  Future<void> select(WidgetTester tester, BridgeView view) async {
    await reach(tester, view);
    await tap(tester, handle(view));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
  }

  List<String> order() => [for (final view in views()) view.id];

  testWidgets('the handle stays while a pointer travels to it, and exactly '
      'one shows between Blocks', (tester) async {
    await kit.show(tester, [
      const TextPart('Plan', .heading1),
      const TextPart('one\ntwo\nthree', .bullet),
      const CodePart('x'),
      TablePart(expenses),
    ]);
    final mouse = await hover(tester, text(0));
    Future<void> travel(Offset from, Offset to, Finder shown) async {
      final steps = (to - from).distance.ceil();
      for (var step = 0; step <= steps; step++) {
        await mouse.moveTo(Offset.lerp(from, to, step / steps)!);
        await tester.pump();
        expect(shown, findsOneWidget, reason: '$step of $steps');
      }
    }

    final handles = find.byWidgetPredicate(
      (widget) => switch (widget.key) {
        ValueKey(:final String value) => value.startsWith('handle '),
        _ => false,
      },
    );
    for (final width in [1400.0, 960.0]) {
      await tester.binding.setSurfaceSize(Size(width, 900));
      await tester.pumpAndSettle();
      Rect body(BridgeView view) =>
          tester.getRect(find.byKey(Key('flow ${view.id}')));
      for (final view in views()) {
        final Rect(:topLeft, :bottomLeft) = body(view);
        await mouse.moveTo(topLeft + const Offset(20, 20));
        await tester.pumpAndSettle();
        final to = tester.getCenter(handle(view));
        for (final from in [
          Offset(topLeft.dx + 20, to.dy),
          bottomLeft + const Offset(20, -4),
        ]) {
          await travel(from, to, handle(view));
          await travel(to, to - const Offset(20, 0), handle(view));
        }
      }
      await travel(
        body(views().first).topLeft + const Offset(20, 20),
        body(views().last).topLeft + const Offset(20, 20),
        handles,
      );
    }
  });

  testWidgets('the handle is centred on the first line of its Block', (
    tester,
  ) async {
    for (final parts in [
      <Part>[
        const TextPart('Plan', .heading1),
        const TextPart('Plan', .heading2),
        const TextPart('Plan', .heading3),
        const TextPart('Five days\nin Lisbon'),
        const TextPart('one\ntwo', .bullet),
        const TextPart('Pack', .todo),
        const TextPart('Boa viagem', .quote),
        const TextPart(''),
        const CodePart('x'),
      ],
      <Part>[TablePart(expenses), const CalculationPart([])],
    ]) {
      await kit.show(tester, parts);
      for (final (index, view) in views().indexed) {
        final body = find.byKey(Key('flow ${view.id}'));
        await hover(tester, body);
        final line = view.kind == .section
            ? tester
                  .state<LineFieldState>(
                    find.descendant(of: body, matching: find.byType(LineField)),
                  )
                  .rectAt(0)!
            : tester.getRect(
                find
                    .descendant(
                      of: body,
                      matching: find.byWidgetPredicate(
                        (widget) => switch (widget) {
                          EditableText() => true,
                          RichText(:final text) =>
                            (text.toPlainText().runes.firstOrNull ?? 0xE000) <
                                0xE000,
                          _ => false,
                        },
                      ),
                    )
                    .first,
              );
        expect(
          tester.getCenter(handle(view)).dy,
          moreOrLessEquals(line.center.dy, epsilon: 1),
          reason: '${view.kind} $index',
        );
      }
      await pointer!.moveTo(.zero);
      await tester.pumpWidget(const SizedBox());
    }
  });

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

  Iterable<String?> historyAsked() => kit.core
      .called('history')
      .map((args) => (args['asked'] as BridgeEntryQuery).block);

  testWidgets('Block history opens History for that Block only', (
    tester,
  ) async {
    await section(tester);
    final code = views()[2];
    await reach(tester, code);
    await tap(tester, handle(code));
    await tap(tester, find.byKey(const Key('block history')));
    expect(find.byKey(const Key('history')), findsOneWidget);
    expect(historyAsked(), contains(code.block));
    expect(find.byKey(const Key('filter block')), findsOneWidget);
    await tester.tap(find.byKey(const Key('filter block')));
    await tester.pumpAndSettle();
    expect(historyAsked().last, isNull);
  });

  testWidgets('⌘⇧↑↓ move a selected Block past a whole Section; ⌫ removes '
      'the Block', (tester) async {
    await section(tester);
    final [plan, days, code, ideas] = views();
    await select(tester, code);
    await chord(tester, .arrowDown);
    expect(order(), [plan.id, days.id, ideas.id, code.id]);
    await chord(tester, .arrowUp);
    expect(order(), [plan.id, days.id, code.id, ideas.id]);
    await key(tester, .backspace);
    expect(order(), isNot(contains(code.id)));
    expect(
      kit.texts,
      containsAllInOrder(['Plan', 'Five days in Lisbon', 'Ideas']),
    );
  });
}
