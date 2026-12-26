import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'focus_kit.dart';

class const _Thirty() extends StatefulWidget {
  @override
  State<_Thirty> createState() => _ThirtyState();
}

class _ThirtyState() extends State<_Thirty> {
  var _chosen = 0;

  @override
  Widget build(BuildContext context) {
    final picker = Picker(
      field: null,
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

      final mouse = await tester.createGesture(kind: .mouse);
      await mouse.addPointer(location: .zero);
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

      await tester.sendKeyEvent(.home);
      await tester.pumpAndSettle();
      expect(offset(), 0);
      await tester.sendKeyEvent(.arrowDown);
      await tester.pumpAndSettle();
      expect(offset(), 0);
      for (var step = 0; step < 8; step++) {
        await tester.sendKeyEvent(.arrowDown);
        await tester.pump();
      }
      await tester.pumpAndSettle();
      final menu = tester.getRect(find.byType(Menu));
      final nine = tester.getRect(find.text('Model 9'));
      expect(nine.bottom, lessThanOrEqualTo(menu.bottom));
      expect(nine.top, greaterThan(menu.top));
    },
  );

  testWidgets('a menu too tall for the room below its button moves up and '
      'scrolls', (tester) async {
    var room = 200.0;
    late StateSetter change;
    await pumpApp(
      tester,
      Scaffold(
        body: Align(
          alignment: .bottomLeft,
          child: StatefulBuilder(
            builder: (context, setState) {
              change = setState;
              return AnchoredMenu(
                menu: (_) => Menu(
                  width: 200,
                  entries: [
                    for (var row = 0; row * 32 < room; row++)
                      MenuRow(label: 'Row $row', onTap: () {}),
                  ],
                ),
                child: const SizedBox(width: 80, height: 32),
              );
            },
          ),
        ),
      ),
    );
    final window = tester.view.physicalSize.height;
    final menu = find.byType(Menu);
    final scale = tester.view.devicePixelRatio;
    expect(tester.getRect(menu).bottom, lessThanOrEqualTo(window / scale));
    expect(tester.getRect(menu).height, greaterThan(200));
    change(() => room = 4000);
    await tester.pumpAndSettle();
    expect(tester.getRect(menu).top, greaterThanOrEqualTo(0));
    expect(tester.getRect(menu).bottom, lessThanOrEqualTo(window / scale));
  });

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
      await tester.sendKeyEvent(.arrowDown);
      await tester.sendKeyEvent(.arrowRight);
      await tester.pumpAndSettle();
      expectOne(find.text('Path'));
      await tester.sendKeyEvent(.arrowDown);
      await tester.sendKeyEvent(.enter);
      expect(picked, ['branch']);
      await tester.sendKeyEvent(.arrowLeft);
      await tester.pumpAndSettle();
      expectNone(find.text('Path'));
      await tester.sendKeyEvent(.enter);
      await tester.pumpAndSettle();
      expectOne(find.text('Path'));
    },
  );

  testWidgets(
    'a context menu is 256 wide with 32 px rows, its highlighted row on the '
    'glass highlight and its dividers on the rim',
    (tester) async {
      const light = WsPalette.light;
      await pumpApp(
        tester,
        Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => showContextMenu<String>(
                context,
                .zero,
                (choose) => [
                  MenuRow(
                    key: const Key('copy'),
                    label: 'Copy',
                    onTap: () => choose('copy'),
                  ),
                  const MenuDivider(),
                  MenuRow(label: 'Paste', onTap: () => choose('paste')),
                ],
              ),
              child: const Text('Open'),
            ),
          ),
        ),
      );
      await tap(tester, find.text('Open'));
      expect(tester.getSize(find.byType(Menu)).width, 256);
      final copy = find.byKey(const Key('copy'));
      expect(tester.getSize(copy).height, 32);
      expect(
        tester.widget<Divider>(find.byType(Divider)).color,
        light.glassRim,
      );
      await tester.sendKeyEvent(.arrowDown);
      await tester.pumpAndSettle();
      final row = tester.widget<Container>(copy).decoration! as BoxDecoration;
      expect(row.color, light.glassHighlight);
      expect(row.border, Border.all(color: light.glassHighlightRim));
    },
  );
}
