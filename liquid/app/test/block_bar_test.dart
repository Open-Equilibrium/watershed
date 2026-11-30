import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/workspace/block_bar.dart';

import 'focus_kit.dart';

void main() {
  testWidgets(
    'More opens the shared menu with the rows a Block gives it, and a row runs its action',
    (tester) async {
      final taken = <String>[];
      final more = OverlayPortalController();
      await pumpApp(
        tester,
        Scaffold(
          body: Center(
            child: BlockBar(
              name: 'sample',
              more: more,
              hovered: true,
              buttons: [
                LiquidIconButton(
                  key: const Key('sample save'),
                  icon: LucideIcons.download,
                  tooltip: 'Save as…',
                  onPressed: () => taken.add('save'),
                ),
              ],
              rows: [
                MenuRow(
                  key: const ValueKey('sample Rename'),
                  label: 'Rename',
                  onTap: () => taken.add('rename'),
                ),
                const MenuDivider(),
                MenuRow(
                  key: const ValueKey('sample Delete'),
                  label: 'Delete',
                  danger: true,
                  onTap: () {
                    taken.add('delete');
                    more.hide();
                  },
                ),
              ],
            ),
          ),
        ),
      );

      await tester.tap(find.byKey(const Key('sample save')));
      await tester.pumpAndSettle();
      expect(taken, ['save']);

      await tester.tap(find.byKey(const Key('sample more')));
      await tester.pumpAndSettle();
      expect(find.byType(Menu), findsOneWidget);
      expect(more.isShowing, isTrue);

      await tester.tap(find.byKey(const ValueKey('sample Delete')));
      await tester.pumpAndSettle();
      expect(taken, ['save', 'delete']);
      expect(more.isShowing, isFalse);
    },
  );
}
