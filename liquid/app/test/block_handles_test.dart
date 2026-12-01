import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/code_block.dart';
import 'package:liquid/src/workspace/section_block.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show mutation;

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

  testWidgets('hovering a Block shows its handle', (tester) async {
    await section(tester);
    final [plan, _, code, _] = views();
    expectNone(handle(code));
    await hover(tester, slot(code));
    expectOne(handle(code));
    await hover(tester, text(0));
    expectOne(handle(plan));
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

  testWidgets('Block history opens History for that Block only', (
    tester,
  ) async {
    await section(tester);
    final code = views()[2];
    await reach(tester, code);
    await tap(tester, handle(code));
    await tap(tester, find.byKey(const Key('block history')));
    expect(find.byKey(const Key('history')), findsOneWidget);
    expect(kit.fake.historyAsked.last.block, code.block);
    expect(find.byKey(const Key('filter block')), findsOneWidget);
    await tester.tap(find.byKey(const Key('filter block')));
    await tester.pumpAndSettle();
    expect(kit.fake.historyAsked.last.block, isNull);
  });

  testWidgets('clicking the handle again closes the Block menu', (
    tester,
  ) async {
    await section(tester);
    final code = views()[2];
    await reach(tester, code);
    await tap(tester, handle(code));
    expectOne(find.byType(Menu));
    await tap(tester, handle(code));
    expectNone(find.byType(Menu));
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

  testWidgets('Tab onto a Block selects it, so ⌘⇧↓ moves it and ⌫ removes '
      'it with no mouse', (tester) async {
    await section(tester);
    final [plan, days, code, ideas] = views();
    await tabTo(tester, slot(code));
    await chord(tester, LogicalKeyboardKey.arrowDown);
    expect(order(), [plan.id, days.id, ideas.id, code.id]);
    await key(tester, LogicalKeyboardKey.backspace);
    expect(order(), [plan.id, days.id, ideas.id]);
  });

  testWidgets('a Section Block shows its handle and moves with ⌘⇧↓', (
    tester,
  ) async {
    await section(tester);
    final [plan, days, code, ideas] = views();
    await hover(tester, slot(plan));
    expectOne(handle(plan));
    await select(tester, plan);
    await chord(tester, LogicalKeyboardKey.arrowDown);
    expect(order(), [days.id, plan.id, code.id, ideas.id]);
  });

  testWidgets('⌫ at the start of a Code Block’s code keeps the Block', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Plan'),
      const CodePart('x'),
      const TextPart('Ideas'),
    ]);
    final code = find.descendant(
      of: find.byType(CodeBlock),
      matching: find.byKey(const Key('code')),
    );
    final mouse = await hover(tester, code);
    await mouse.down(tester.getCenter(code));
    await mouse.up();
    await tester.pumpAndSettle();
    tester.widget<TextField>(code).controller!.selection =
        const TextSelection.collapsed(offset: 0);
    await tester.pump();
    await key(tester, LogicalKeyboardKey.backspace);
    expectOne(find.byType(CodeBlock));
    expectOne(find.text('x'));
  });

  testWidgets(
    'a selected Code Block keeps itself when ⌫ is typed in its code',
    (tester) async {
      await kit.show(tester, [
        const TextPart('Plan'),
        const CodePart('xy'),
        const TextPart('Ideas'),
      ]);
      final block = views()[1];
      await select(tester, block);
      final code = find.descendant(
        of: find.byType(CodeBlock),
        matching: find.byKey(const Key('code')),
      );
      final mouse = await hover(tester, code);
      await mouse.down(tester.getCenter(code));
      await mouse.up();
      await tester.pumpAndSettle();
      tester.widget<TextField>(code).controller!.selection =
          const TextSelection.collapsed(offset: 1);
      await tester.pump();
      await key(tester, LogicalKeyboardKey.backspace);
      expectOne(find.byType(CodeBlock));
    },
  );

  testWidgets('an arranged Page shows each Block’s handle outside Arrange '
      'mode', (tester) async {
    await section(tester);
    final [plan, _, code, _] = views();
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTile,
        page: kit.page,
        view: plan.id,
        tile: const BridgeTile(column: 0, span: 12),
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('arranged page')));
    await hover(tester, slot(code));
    expectOne(handle(code));
  });

  testWidgets('⌫ on a Table’s last View asks first', (tester) async {
    await section(tester, const TablePart([]));
    await select(tester, views()[2]);
    await key(tester, LogicalKeyboardKey.backspace);
    expectOne(find.textContaining('Delete the last View of'));
    expect(views(), hasLength(4));
  });
}
