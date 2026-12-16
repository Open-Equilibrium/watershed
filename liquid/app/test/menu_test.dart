import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';

import 'focus_kit.dart';

class _Thirty extends StatefulWidget {
  const _Thirty();

  @override
  State<_Thirty> createState() => _ThirtyState();
}

class _ThirtyState extends State<_Thirty> {
  var _chosen = 0;

  @override
  Widget build(BuildContext context) {
    final picker = Picker(
      count: 30,
      chosen: _chosen,
      onChoose: (index) => setState(() => _chosen = index),
      onTake: (_) {},
    );
    return Focus(
      autofocus: true,
      onKeyEvent: (_, event) => picker.key(event),
      child: SizedBox(
        width: 200,
        height: 200,
        child: picker.menu(
          (index, take) => MenuRow(label: 'Model $index', onTap: take),
        ),
      ),
    );
  }
}

void main() {
  testWidgets(
    'a hovered row never scrolls a menu, and a keyboard move scrolls only '
    'as far as it needs',
    (tester) async {
      await pumpApp(tester, const Scaffold(body: Center(child: _Thirty())));
      final scroll = find.descendant(
        of: find.byType(Menu),
        matching: find.byType(Scrollable),
      );
      double offset() => tester.state<ScrollableState>(scroll).position.pixels;
      Future<void> wheel(double dy) async {
        await tester.sendEventToBinding(
          PointerScrollEvent(
            position: tester.getCenter(find.byType(Menu)),
            scrollDelta: Offset(0, dy),
          ),
        );
        await tester.pumpAndSettle();
      }

      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      addTearDown(mouse.removePointer);
      await wheel(300);
      final scrolled = offset();
      expect(scrolled, greaterThan(0));
      await mouse.moveTo(tester.getCenter(find.byType(Menu)));
      await tester.pumpAndSettle();
      expect(offset(), scrolled);
      await wheel(300);
      final scrolledAgain = offset();
      await mouse.moveTo(tester.getCenter(find.byType(Menu)));
      await tester.pumpAndSettle();
      expect(offset(), scrolledAgain);

      await tester.sendKeyEvent(LogicalKeyboardKey.home);
      await tester.pumpAndSettle();
      expect(offset(), 0);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pumpAndSettle();
      expect(offset(), 0);
      for (var step = 0; step < 8; step++) {
        await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
        await tester.pump();
      }
      await tester.pumpAndSettle();
      final menu = tester.getRect(find.byType(Menu));
      final nine = tester.getRect(find.text('Model 9'));
      expect(nine.bottom, lessThanOrEqualTo(menu.bottom));
      expect(nine.top, greaterThan(menu.top));
    },
  );

  testWidgets(
    'a submenu opens with →, its rows take ↓ and Enter, and ← returns '
    'to its row',
    (tester) async {
      final picked = <String>[];
      await pumpApp(
        tester,
        Scaffold(
          body: Center(
            child: Menu(
              width: 200,
              entries: [
                MenuRow.submenu(
                  label: 'Copy',
                  submenu: [
                    MenuRow(label: 'Path', onTap: () => picked.add('path')),
                    MenuRow(label: 'Branch', onTap: () => picked.add('branch')),
                  ],
                ),
                MenuRow(label: 'Delete', onTap: () => picked.add('delete')),
              ],
            ),
          ),
        ),
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.pumpAndSettle();
      expectOne(find.text('Path'));
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      expect(picked, ['branch']);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
      await tester.pumpAndSettle();
      expectNone(find.text('Path'));
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expectOne(find.text('Path'));
    },
  );
}
