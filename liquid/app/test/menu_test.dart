import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/theme/icons.dart';

import 'focus_kit.dart';

void main() {
  testWidgets('the highlight stays on a row when the rows shrink under it', (
    tester,
  ) async {
    final rows = ValueNotifier(3);
    final taken = <String>[];
    await pumpApp(
      tester,
      Scaffold(
        body: Center(
          child: ListenableBuilder(
            listenable: rows,
            builder: (context, _) => Menu(
              width: 200,
              entries: [
                for (var index = 0; index < rows.value; index++)
                  MenuRow(
                    label: 'Row $index',
                    onTap: () => taken.add('Row $index'),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pumpAndSettle();
    rows.value = 1;
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(taken, ['Row 0']);
  });

  testWidgets(
    'arrows skip disabled rows and wrap, Home and End jump, ⏎ takes the highlighted row, esc is left to the menu owner',
    (tester) async {
      final taken = <String>[];
      var closed = false;
      await pumpApp(
        tester,
        Scaffold(
          body: Center(
            child: CallbackShortcuts(
              bindings: {
                const Keys(LogicalKeyboardKey.escape).activator: () =>
                    closed = true,
              },
              child: Menu(
                width: 200,
                entries: [
                  const MenuHeading('Group'),
                  MenuRow(label: 'One', onTap: () => taken.add('One')),
                  const MenuRow(label: 'Off'),
                  MenuRow(label: 'Two', onTap: () => taken.add('Two')),
                  const MenuDivider(),
                  MenuRow(
                    label: 'Three',
                    danger: true,
                    onTap: () => taken.add('Three'),
                  ),
                ],
              ),
            ),
          ),
        ),
      );

      Future<void> press(LogicalKeyboardKey key) async {
        await tester.sendKeyEvent(key);
        await tester.pumpAndSettle();
      }

      await press(LogicalKeyboardKey.arrowDown);
      await press(LogicalKeyboardKey.arrowDown);
      await press(LogicalKeyboardKey.enter);
      expect(taken, ['Two']);

      await press(LogicalKeyboardKey.end);
      await press(LogicalKeyboardKey.enter);
      expect(taken, ['Two', 'Three']);

      await press(LogicalKeyboardKey.home);
      await press(LogicalKeyboardKey.arrowUp);
      await press(LogicalKeyboardKey.enter);
      expect(taken, ['Two', 'Three', 'Three']);

      await press(LogicalKeyboardKey.escape);
      expect(closed, isTrue);
    },
  );

  testWidgets('a menu button opens with its icon and ↓⏎ reports the row', (
    tester,
  ) async {
    final picked = <String>[];
    await pumpApp(
      tester,
      Scaffold(
        body: Center(
          child: MenuButton<String>(
            icon: LucideIcons.ellipsis,
            tooltip: 'More actions',
            onSelected: picked.add,
            entries: (choose) => [
              MenuRow(label: 'Copy', onTap: () => choose('copy')),
              MenuRow(
                label: 'Delete',
                danger: true,
                onTap: () => choose('delete'),
              ),
            ],
          ),
        ),
      ),
    );
    await tester.tap(find.byTooltip('More actions'));
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(picked, ['copy']);
  });

  testWidgets('esc closes a menu button’s menu and returns focus to its '
      'trigger', (tester) async {
    final trigger = FocusNode(debugLabel: 'Trigger');
    addTearDown(trigger.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: Center(
          child: MenuButton<String>(
            entries: (choose) => [
              MenuRow(label: 'One', onTap: () => choose('one')),
            ],
            trigger: (open) => Focus(
              focusNode: trigger,
              child: GestureDetector(onTap: open, child: const Text('Open')),
            ),
          ),
        ),
      ),
    );
    trigger.requestFocus();
    await tester.pump();
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    expect(find.text('One'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    expect(find.text('One'), findsNothing);
    expect(trigger.hasPrimaryFocus, isTrue);
  });

  testWidgets('esc closes a menu anchored to its button', (tester) async {
    final menu = OverlayPortalController();
    await pumpApp(
      tester,
      Scaffold(
        body: Center(
          child: AnchoredMenu(
            controller: menu,
            menu: (_) =>
                const Menu(width: 200, entries: [MenuRow(label: 'One')]),
            child: const SizedBox.square(dimension: 40),
          ),
        ),
      ),
    );
    menu.show();
    await tester.pumpAndSettle();
    expect(find.text('One'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('One'), findsNothing);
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
