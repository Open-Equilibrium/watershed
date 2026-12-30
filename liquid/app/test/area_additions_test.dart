import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/area_heading.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/source_page.dart';
import 'package:liquid/src/workspace/start_choices.dart';
import 'package:liquid/src/workspace/template_picker.dart';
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
  Finder fold(String name) => find.byKey(Key('fold $name'));
  Finder inSidebar(String text) =>
      inside(find.byType(Sidebar), find.text(text));
  bool inTitle(WidgetTester tester) =>
      tester.widget<TextField>(title).focusNode!.hasFocus;
  bool onChoice(String label) =>
      Focus.of(inside(choices, find.text(label)).evaluate().single)
          .hasPrimaryFocus;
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

  testWidgets('Tab goes from the title into the choices, arrows move, ⏎ '
      'chooses and esc goes back', (tester) async {
    await show(tester);
    await add(tester);
    await key(tester, .tab);
    expect(onChoice('From template…'), isTrue);
    await key(tester, .arrowLeft);
    expect(onChoice('Import…'), isTrue);
    await key(tester, .escape);
    expect(inTitle(tester), isTrue);
    await key(tester, .tab);
    expect(onChoice('Import…'), isTrue);
    await key(tester, .tab);
    expect(FocusManager.instance.primaryFocus!.debugLabel, 'Section');
    await chord(tester, .shift, .tab);
    expect(onChoice('Import…'), isTrue);
    await key(tester, .tab);
    await key(tester, .tab);
    expect(
      FocusManager.instance.primaryFocus!.debugLabel,
      isNot(anyOf('Section', startsWith('Start with'))),
    );
    await tap(tester, title);
    await key(tester, .tab);
    await chord(tester, .shift, .tab);
    expect(inTitle(tester), isTrue);

    await key(tester, .tab);
    await key(tester, .arrowRight);
    await key(tester, .arrowRight);
    expect(onChoice('Table'), isTrue);
    await key(tester, .enter);
    expect(kit.core.applied.single.kind, BridgeMutationKind.createPage);
    expect(kit.core.viewsOf(kit.workspace.open.value!.page), hasLength(1));
    expect(inTitle(tester), isTrue);
    expectNone(choices);
  });

  testWidgets('a choice that is canceled leaves the empty Page with the cursor '
      'in its title', (tester) async {
    await show(tester);
    await add(tester);
    await tap(tester, find.text('Import…'));
    expect(inTitle(tester), isTrue);
    await tap(tester, find.text('Add Source'));
    await tap(tester, find.byKey(const Key('add file source')));
    expect(inTitle(tester), isTrue);
    await key(tester, .tab);
    await key(tester, .enter);
    expectOne(find.byType(TemplatePicker));
    await key(tester, .escape);
    expectNone(find.byType(TemplatePicker));
    expect(inTitle(tester), isTrue);
    expectOne(choices);
    expect(kit.core.applied, isEmpty);
  });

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

  testWidgets('New Page while a Table is open starts in the first Area', (
    tester,
  ) async {
    await kit.show(tester, const [TablePart([])]);
    kit.workspace.open.value = .table(kit.blockAt(0));
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(.metaLeft);
    await chord(tester, .shiftLeft, .keyN);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
    await typeInto(tester, title, 'Lisbon');
    expect(pages().last.title, 'Lisbon');
  });

  testWidgets('a screen reader hears the Area of a new Page and the choices as '
      'one group', (tester) async {
    final semantics = tester.ensureSemantics();
    await show(tester);
    await add(tester);
    final name = kit.core.areas.single.name;
    expectOne(find.bySemanticsLabel(RegExp('^New Page in $name. Title')));
    expectOne(find.bySemanticsLabel('Start with'));
    semantics.dispose();
  });

  testWidgets('the name of an Area selects its heading and the rest folds at '
      'once, which its hover shows', (tester) async {
    await show(tester);
    final name = kit.core.areas.single.name;
    Color? arrow() =>
        tester.widget<Icon>(inside(fold(name), find.byType(Icon))).color;
    expect(arrow(), tester.element(heading).ws.textMuted);
    await tester.tap(named(name));
    await tester.pump(kDoubleTapTimeout);
    await tester.pumpAndSettle();
    expect(arrow(), tester.element(heading).ws.text);
    expectOne(inSidebar('Trip'));
    expect(
      FocusManager.instance.primaryFocus!.debugLabel,
      contains('Area heading'),
    );

    expect(
      tester.getTopLeft(fold(name)).dx,
      tester.getTopRight(named(name)).dx,
      reason: 'the arrow stands beside the name',
    );
    expect(
      tester.getSize(named(name)).width,
      lessThan(tester.getSize(find.text(name).first).width + 8),
    );
    Color? shade() =>
        (tester.widget<Container>(fold(name)).decoration! as BoxDecoration)
            .color;
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: tester.getCenter(named(name)));
    await tester.pump();
    expect(shade(), isNull);
    await mouse.moveTo(tester.getCenter(fold(name)));
    await tester.pump();
    expect(shade(), tester.element(heading).ws.hover);
    await mouse.removePointer();

    await tester.tap(fold(name));
    await tester.pump();
    expectNone(inSidebar('Trip'));
    await tester.tap(fold(name));
    await tester.pump();
    expectOne(inSidebar('Trip'));

    await key(tester, .enter);
    expectNone(inSidebar('Trip'));
    await key(tester, .enter);
    await chord(tester, .shift, .f10);
    expectOne(find.byKey(const Key('import files')));
    await key(tester, .escape);
    await key(tester, .tab);
    await key(tester, .enter);
    expectOne(choices);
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
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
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
