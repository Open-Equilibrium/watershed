import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';

import 'focus_kit.dart';

void main() {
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
