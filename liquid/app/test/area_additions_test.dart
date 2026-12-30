import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/area_heading.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/source_page.dart';
import 'package:liquid/src/workspace/start_choices.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);
  final title = find.byKey(const Key('page-title'));
  final choices = find.byType(StartChoices);
  final heading = find.byType(AreaHeading);

  String area() => kit.core.areas.single.id;
  List<BridgePage> pages() => kit.core.pagesOf(area());
  Finder named(String name) => find.byKey(Key('name $name'));

  Finder inSidebar(String text) =>
      inside(find.byType(Sidebar), find.text(text));

  String status(WidgetTester tester) =>
      tester.widget<Text>(find.byKey(const Key('status'))).data!;

  Future<void> show(WidgetTester tester) async {
    SourcePlatform.pick = ({bool multiple = false}) async => const [];
    await kit.show(tester, const [TextPart('October')]);
    await kit.workspace.rename(kit.page, 'Trip');
    await tester.pumpAndSettle();
    kit.core.applied.clear();
  }

  Future<void> add(WidgetTester tester) =>
      tap(tester, inside(heading, find.byTooltip('New Page')));

  testWidgets('a Source takes over the tab of a stored Page that is empty, and '
      'the Page stays in the Area', (tester) async {
    await show(tester);
    await add(tester);
    await typeInto(tester, title, 'L');
    expectNone(find.byType(StartChoices));
    await typeInto(tester, title, '');
    final tabs = find.byKey(const Key('new tab'));
    expectOne(tabs);
    SourcePlatform.pick = ({bool multiple = false}) async => [
      kit.core.file('plan.pdf'),
    ];
    await tap(tester, find.text('Add Source'));
    await tap(tester, find.byKey(const Key('add file source')));
    expectOne(find.byType(SourcePage));
    expectNone(find.byType(WorkspacePage));
    expect(pages(), hasLength(2));
    expectOne(inSidebar('plan.pdf'));
    expectOne(inSidebar('Untitled'));
  });

  testWidgets('a template chosen on an empty Page inside another makes the new '
      'Page there', (tester) async {
    await show(tester);
    final template = kit.core.pagesOf(area()).single.id;
    await kit.workspace.templates.save(template);
    await tester.pumpAndSettle();
    final own = kit.workspace.templates.own.single.id;
    kit.workspace.newPage(area(), parent: kit.page);
    await tester.pumpAndSettle();
    await tap(tester, find.text('From template…'));
    await tap(tester, find.byKey(ValueKey('pick $own')));
    final made = kit.core.applied.last;
    expect(made.kind, BridgeMutationKind.createPageFrom);
    expect(made.parent, kit.page);
    expectNone(choices);
  });

  testWidgets('an Area is renamed in its place: ⏎ or leaving keeps the name, '
      'esc does not', (tester) async {
    await show(tester);
    final name = kit.core.areas.single.name;
    final field = find.byKey(const Key('area name'));
    String stored() => kit.core.areas.single.name;

    await tester.tap(named(name));
    await tester.pump(kDoubleTapMinTime);
    await tap(tester, named(name));
    final edited = tester.widget<TextField>(field).controller!;
    expect(edited.selection.textInside(edited.text), name);
    expectOne(inSidebar('Trip'));
    await tester.enterText(field, 'Travel');
    await key(tester, .escape);
    expect(stored(), name);
    expectOne(named(name));

    await key(tester, .f2);
    await tester.enterText(field, 'Travel');
    await pressDone(tester);
    expect(stored(), 'Travel');

    await tap(tester, heading, buttons: kSecondaryButton);
    await tap(tester, find.text('Rename'));
    await tester.enterText(field, 'Work');
    await tap(tester, title);
    expect(stored(), 'Work');

    kit.core.refuseKinds = {.renameArea};
    await tester.tap(named('Work'));
    await tester.pump(kDoubleTapTimeout);
    await key(tester, .f2);
    await tester.enterText(field, 'Home');
    await tap(tester, title);
    expectOne(named('Work'));
    expect(status(tester), contains('did not rename'));
  });
}
