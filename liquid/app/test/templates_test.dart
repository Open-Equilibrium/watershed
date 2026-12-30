import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/agent/status_bar.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);

  Finder inSidebar(String text) =>
      inside(find.byType(Sidebar), find.text(text));

  Future<void> rowMenu(WidgetTester tester, String row, String action) async {
    await tester.tapAt(
      tester.getCenter(inSidebar(row).first),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text(action).last);
  }

  Future<String> titled(WidgetTester tester, String title) async {
    await kit.show(tester, const [TextPart('Wins')]);
    kit.core.applied.clear();
    final area = kit.workspace.areaOfPage(kit.page)!;
    await kit.workspace.rename(kit.page, title);
    await tester.pumpAndSettle();
    return area;
  }

  testWidgets('Save as template lists it under Templates, and it makes '
      'new Pages from the area’s + and its own header', (tester) async {
    final area = await titled(tester, 'Weekly review');
    await rowMenu(tester, 'Weekly review', 'Save as template');
    final template = kit.core.pagesOf(area).last;
    expect(template.template, isTrue);
    expectOne(find.byKey(const Key('fold Templates')));
    expect(
      find.byKey(ValueKey('template ${template.id}')),
      findsOneWidget,
      reason: 'listed under Templates',
    );
    expect(
      inside(find.byType(Sidebar), find.byKey(ValueKey(template.id))),
      findsNothing,
      reason: 'not among the area’s Pages',
    );
    expect(kit.workspace.open.value?.page, template.id);
    expectOne(find.byKey(const Key('template line')));
    expectOne(find.text('Saved “Weekly review” as a template'));

    await tap(tester, find.byKey(const Key('use template')));
    final made = kit.core.pagesOf(area).last;
    expect((made.title, made.template), ('Weekly review', false));
    expect(kit.workspace.open.value?.page, made.id);

    await areaMenu(tester);
    await tap(tester, find.byKey(const Key('from template')));
    await tap(tester, find.byKey(ValueKey('pick ${template.id}')));
    final again = kit.core.pagesOf(area).last;
    expect(again.id, isNot(made.id));
    expect(
      kit.core.applied
          .where((m) => m.kind == .createPageFrom)
          .map((m) => (m.area, m.template)),
      [(area, template.id), (area, template.id)],
    );
  });

  testWidgets('a long notice takes the free width of the status bar', (
    tester,
  ) async {
    await titled(tester, 'Weekly review');
    kit.workspace.inform('Saved. ' * 10);
    await tester.pumpAndSettle();
    final said = inside(find.byKey(const Key('status')), find.byType(RichText));
    final shown = tester.renderObject<RenderParagraph>(said);
    expect(shown.didExceedMaxLines, isFalse);
    await tester.pump(noticeFade);
  });

  testWidgets('/ and a template’s name put its Blocks into the Page', (
    tester,
  ) async {
    final area = await titled(tester, 'Weekly review');
    final page = kit.page;
    await rowMenu(tester, 'Weekly review', 'Save as template');
    final template = kit.core.pagesOf(area).last;
    kit.workspace.open.value = OpenPage(area, page);
    await tester.pumpAndSettle();
    await place(tester, 0, (para: 0, offset: 4));
    await key(tester, .enter);
    await typeIn(tester, '/');
    await typeIn(tester, 'weekly');
    expect(find.text('Template'), findsWidgets);
    await key(tester, .enter);
    await tester.pumpAndSettle();
    final inserted = kit.applied(.insertTemplate).single;
    expect((inserted.page, inserted.template), (page, template.id));
  });
}
