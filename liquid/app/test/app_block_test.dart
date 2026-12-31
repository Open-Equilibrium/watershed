import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show OpenPage;

import 'focus_kit.dart';
import 'core_kit.dart';

void main() {
  Future<void> menu(WidgetTester tester, String view) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(ValueKey(view))),
    );
    await tester.pumpAndSettle();
    await mouse.moveTo(tester.getCenter(find.byKey(Key('handle $view'))));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(Key('handle $view')));
    await mouse.removePointer();
  }

  testWidgets('only the last App View moves to Trash', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [AppPart('Fitness')]);
    final view = kit.views.single;
    final area = kit.core.areas.single.id;
    final other = kit
        .change(mutation(.createPage, area: area, text: 'Other'))
        .page!;
    final extra = kit
        .change(
          mutation(
            .addAppView,
            page: other,
            block: view.block,
            text: 'Fitness',
          ),
        )
        .view!;
    await tester.pumpAndSettle();
    await menu(tester, view.id);
    await tap(tester, inside(find.byType(Menu), find.text('Delete')));
    expect(await kit.workspace.workspace.trash(), isEmpty);
    kit.workspace.open.value = OpenPage(area, other);
    await tester.pumpAndSettle();
    await menu(tester, extra);
    await tap(tester, inside(find.byType(Menu), find.text('Move to Trash')));
    expect((await kit.workspace.workspace.trash()).single.item.id, view.block);
    kit.change(mutation(.deletePage, page: other));
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Trash'));
    expectOne(find.textContaining('Restore Page first', findRichText: true));
    await tap(tester, find.text('Fitness').first);
    expectOne(find.text('Restore the Page that held this App first.'));
    await tap(tester, find.text('Other').first);
    await tap(tester, find.text('Delete for good…'));
    await tap(tester, find.text('Delete for good'));
    expectOne(find.text('Returns to Private, on a new Page'));
    await tap(tester, find.text('Restore'));
    expect(kit.workspace.open.value?.page, kit.core.apps.single.page);
    expect(kit.core.pagesOf(area).first.title, 'Fitness');
  });

  testWidgets('Connections… binds a Table to an alias, and Remove unbinds it', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, [
      const TablePart([]),
      const AppPart(
        'Fitness overview',
        connections: [AppConnection(alias: 'workouts', table: null)],
      ),
    ]);
    final table = kit.core.tables.single.id;
    final view = kit.views.last;
    await menu(tester, view.id);
    await tap(tester, inside(find.byType(Menu), find.text('Connections…')));
    final dialog = find.byType(ActionDialog);
    expect(find.text('Connections'), findsOneWidget);
    expectNone(inside(dialog, find.text('Cancel')));
    expectOne(inside(dialog, find.text('Done')));
    expectOne(inside(dialog, find.text('Not connected')));

    await tap(tester, find.byKey(const Key('connect workouts')));
    await tap(tester, inside(find.byType(Menu), find.text('Expenses')));
    final bind = kit.applied(.bindAppConnection).single;
    expect(
      (bind.block, bind.text, bind.table),
      (view.block, 'workouts', table),
    );
    await tester.pumpAndSettle();
    expectOne(inside(dialog, find.text('Expenses')));

    await tap(tester, find.byKey(const Key('disconnect workouts')));
    await tester.pumpAndSettle();
    expect(kit.applied(.unbindAppConnection), hasLength(1));
    expect(
      find.descendant(of: dialog, matching: find.text('Not connected')),
      findsOneWidget,
    );
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(dialog, findsNothing);
  });
}
