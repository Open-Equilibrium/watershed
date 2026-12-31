import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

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

  testWidgets('Save as template keeps it out of the sidebar, and it makes '
      'new Pages from the picker and its own header', (tester) async {
    final area = await titled(tester, 'Weekly review');
    await rowMenu(tester, 'Weekly review', 'Save as template');
    final template = kit.core.pagesOf(area).last;
    expect(template.template, isTrue);
    expectOne(inSidebar('Weekly review'));
    expectNone(inSidebar('Templates'));
    expectNone(inSidebar('Ticket board'));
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

    await place(tester, 0, (para: 0, offset: 4));
    await key(tester, .enter);
    await typeIn(tester, '/');
    await typeIn(tester, 'weekly');
    await key(tester, .enter);
    await tester.pumpAndSettle();
    expect(kit.applied(.insertTemplate).single.template, template.id);
  });
}
