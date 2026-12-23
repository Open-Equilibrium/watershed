import 'dart:io';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/agent/tabs/new_tab_page.dart';
import 'package:liquid/src/rust/api/templates.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/area_heading.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/source_page.dart';
import 'package:liquid/src/workspace/start_choices.dart';
import 'package:liquid/src/workspace/template_picker.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit(statusBar: true);
  final title = find.byKey(const Key('page-title'));
  final choices = find.byType(StartChoices);
  final heading = find.byType(AreaHeading);

  String area() => kit.fake.areas.single.id;
  List<BridgePage> pages() => kit.fake.pages[area()]!;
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
    kit.fake.applied.clear();
  }

  Future<void> add(WidgetTester tester) =>
      tap(tester, inside(heading, find.byTooltip('New Page')));

  Future<void> native(
    WidgetTester tester,
    String method,
    Object arguments,
  ) async {
    await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
      'desktop_drop',
      const StandardMethodCodec().encodeMethodCall(
        MethodCall(method, arguments),
      ),
      (_) {},
    );
    await tester.pumpAndSettle();
  }

  Future<void> over(WidgetTester tester, Finder at) async {
    final Offset(:dx, :dy) = tester.getCenter(at);
    await native(tester, 'entered', [dx, dy]);
    await native(tester, 'updated', [dx, dy]);
  }

  testWidgets('＋ opens an empty Page that offers four choices until its first '
      'character, and again once it is empty', (tester) async {
    await show(tester);
    await add(tester);
    expect(inTitle(tester), isTrue);
    for (final label in [
      'From template…',
      'Table',
      'Add Source',
      'Import Markdown…',
    ]) {
      expectOne(inside(choices, find.text(label)));
    }
    final header = find.byKey(const Key('page-header'));
    expectOne(inside(header, find.text('New Page')));
    expectNone(find.byKey(const Key('page menu')));
    expectNone(find.byKey(const Key('arrange')));
    expectNone(find.text('Type to write.'));
    expect(pages(), hasLength(1));
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyK);
    expectOne(find.text('Add Source…'));
    expectNone(find.text('Duplicate Page'));
    await key(tester, LogicalKeyboardKey.escape);

    await typeInto(tester, title, 'L');
    expectNone(choices);
    expectOne(inSidebar('L'));
    expectOne(find.byKey(const Key('page menu')));

    await typeInto(tester, title, '');
    expectOne(choices);
    expect(pages(), hasLength(2));
    await key(tester, LogicalKeyboardKey.enter);
    final line = find.byType(SectionEditor);
    expect(
      tester.getTopLeft(line).dy,
      lessThan(tester.getTopLeft(choices).dy),
      reason: 'the text starts where it stays',
    );
    await typeIn(tester, 'P');
    expectNone(choices);
  });

  testWidgets('Tab goes from the title into the choices, arrows move, ⏎ '
      'chooses and esc goes back', (tester) async {
    await show(tester);
    await add(tester);
    await key(tester, LogicalKeyboardKey.tab);
    expect(onChoice('From template…'), isTrue);
    await key(tester, LogicalKeyboardKey.arrowLeft);
    expect(onChoice('Import Markdown…'), isTrue);
    await key(tester, LogicalKeyboardKey.escape);
    expect(inTitle(tester), isTrue);
    await key(tester, LogicalKeyboardKey.tab);
    expect(onChoice('Import Markdown…'), isTrue);
    await key(tester, LogicalKeyboardKey.tab);
    expect(FocusManager.instance.primaryFocus!.debugLabel, 'Section');
    await chord(tester, LogicalKeyboardKey.shift, LogicalKeyboardKey.tab);
    expect(onChoice('Import Markdown…'), isTrue);
    await key(tester, LogicalKeyboardKey.tab);
    await key(tester, LogicalKeyboardKey.tab);
    expect(
      FocusManager.instance.primaryFocus!.debugLabel,
      isNot(anyOf('Section', startsWith('Start with'))),
    );
    await tap(tester, title);
    await key(tester, LogicalKeyboardKey.tab);
    await chord(tester, LogicalKeyboardKey.shift, LogicalKeyboardKey.tab);
    expect(inTitle(tester), isTrue);

    await key(tester, LogicalKeyboardKey.tab);
    await key(tester, LogicalKeyboardKey.arrowRight);
    await key(tester, LogicalKeyboardKey.arrowRight);
    expect(onChoice('Table'), isTrue);
    await key(tester, LogicalKeyboardKey.enter);
    expect(kit.fake.applied.single.kind, BridgeMutationKind.createPage);
    expect(kit.fake.views[kit.workspace.open.value!.page], hasLength(1));
    expect(inTitle(tester), isTrue);
    expectNone(choices);
  });

  testWidgets('a choice that is canceled leaves the empty Page with the cursor '
      'in its title', (tester) async {
    await show(tester);
    await add(tester);
    await tap(tester, find.text('Import Markdown…'));
    expect(inTitle(tester), isTrue);
    await tap(tester, find.text('Add Source'));
    await tap(tester, find.byKey(const Key('add file source')));
    expect(inTitle(tester), isTrue);
    await key(tester, LogicalKeyboardKey.tab);
    await key(tester, LogicalKeyboardKey.enter);
    expectOne(find.byType(TemplatePicker));
    await key(tester, LogicalKeyboardKey.escape);
    expectNone(find.byType(TemplatePicker));
    expect(inTitle(tester), isTrue);
    expectOne(choices);
    expect(kit.fake.applied, isEmpty);
  });

  testWidgets('a Source takes over the tab of a stored Page that is empty, and '
      'the Page stays in the Area', (tester) async {
    await show(tester);
    await add(tester);
    await typeInto(tester, title, 'L');
    await typeInto(tester, title, '');
    final tabs = find.byKey(const Key('new tab'));
    expectOne(tabs);
    SourcePlatform.pick = ({bool multiple = false}) async => ['/docs/plan.pdf'];
    await tap(tester, find.text('Add Source'));
    await tap(tester, find.byKey(const Key('add file source')));
    expectOne(find.byType(SourcePage));
    expectNone(find.byType(WorkspacePage));
    expect(pages(), hasLength(2));
    expectOne(inSidebar('plan.pdf'));
    expectOne(inSidebar('Untitled'));
  });

  testWidgets('the New tab page starts in the shown Area with the same '
      'choices', (tester) async {
    await show(tester);
    await tap(tester, find.byKey(const Key('new tab')));
    final page = find.byType(NewTabPage);
    final name = kit.fake.areas.single.name;
    expectOne(inside(page, find.text('Start in $name with')));
    await tap(tester, inside(page, find.text('Table')));
    expectNone(page);
    expect(kit.fake.views[pages().last.id], hasLength(1));

    await tap(tester, find.byKey(const Key('new tab')));
    SourcePlatform.pick = ({bool multiple = false}) async => ['/notes/Trip.md'];
    await tap(tester, inside(page, find.text('Import Markdown…')));
    expectNone(page);
    expect(kit.workspace.open.value!.page, pages().last.id);
  });

  testWidgets('a template chosen on an empty Page inside another makes the new '
      'Page there', (tester) async {
    await show(tester);
    final template = kit.fake.pages[area()]!.single.id;
    await kit.workspace.templates.save(
      template,
      const BridgeCopied(pages: false, parts: []),
    );
    await tester.pumpAndSettle();
    kit.workspace.newPage(area(), parent: kit.page);
    await tester.pumpAndSettle();
    await tap(tester, find.text('From template…'));
    await tap(tester, find.byKey(const Key('make from template')));
    final made = kit.fake.applied.last;
    expect(made.kind, BridgeMutationKind.createPageFrom);
    expect(made.parent, kit.page);
    expectNone(choices);
  });

  testWidgets('New Page while a Table is open starts in the first Area', (
    tester,
  ) async {
    await kit.show(tester, const [TablePart([])]);
    kit.workspace.open.value = OpenPage.table(kit.blockAt(0));
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await chord(tester, LogicalKeyboardKey.shiftLeft, LogicalKeyboardKey.keyN);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    await typeInto(tester, title, 'Lisbon');
    expect(pages().last.title, 'Lisbon');
  });

  testWidgets('Markdown dropped on an empty Page or on an Area becomes Pages, '
      'and other files do not', (tester) async {
    await show(tester);
    final folder = Directory.systemTemp.createTempSync('drop');
    addTearDown(() => folder.deleteSync(recursive: true));
    String file(String name) =>
        (File('${folder.path}/$name')..writeAsStringSync('x')).path;
    const hint = 'Drop Markdown files to turn them into Pages';
    final notes = file('Notes.md');
    await over(tester, find.byType(WorkspacePage));
    expectNone(find.text(hint));
    await native(tester, 'exited', const <Object>[]);

    await add(tester);
    await over(tester, find.byType(WorkspacePage));
    expectOne(find.text(hint));
    await native(tester, 'performOperation', [notes, file('plan.pdf')]);
    expectNone(find.text(hint));
    expect(kit.fake.imported, [
      [notes],
    ]);
    expect(status(tester), startsWith('Only Markdown'));
    expect(kit.workspace.titleOf(kit.workspace.open.value!.page), 'Notes');

    for (final name in ['Plans.markdown', 'More.md']) {
      await over(tester, inSidebar('Trip'));
      expect(tester.widget<AreaHeading>(heading).dropping, isTrue);
      await native(tester, 'performOperation', [file(name)]);
      expect(tester.widget<AreaHeading>(heading).dropping, isFalse);
    }
    expect(kit.fake.imported, hasLength(3));
    expect(kit.workspace.titleOf(kit.workspace.open.value!.page), 'Notes');
  });

  testWidgets('a screen reader hears the Area of a new Page and the choices as '
      'one group', (tester) async {
    final semantics = tester.ensureSemantics();
    await show(tester);
    await add(tester);
    final name = kit.fake.areas.single.name;
    expectOne(find.bySemanticsLabel(RegExp('^New Page in $name. Title')));
    expectOne(find.bySemanticsLabel('Start with'));
    semantics.dispose();
  });

  testWidgets('the name of an Area selects its heading and the rest folds at '
      'once, which its hover shows', (tester) async {
    await show(tester);
    final name = kit.fake.areas.single.name;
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
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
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

    await key(tester, LogicalKeyboardKey.enter);
    expectNone(inSidebar('Trip'));
    await key(tester, LogicalKeyboardKey.enter);
    await chord(tester, LogicalKeyboardKey.shift, LogicalKeyboardKey.f10);
    expectOne(find.byKey(const Key('import markdown')));
    await key(tester, LogicalKeyboardKey.escape);
    await key(tester, LogicalKeyboardKey.tab);
    await key(tester, LogicalKeyboardKey.enter);
    expectOne(choices);
  });

  testWidgets('an Area is renamed in its place: ⏎ or leaving keeps the name, '
      'esc does not', (tester) async {
    await show(tester);
    final name = kit.fake.areas.single.name;
    final field = find.byKey(const Key('area name'));
    String stored() => kit.fake.areas.single.name;

    await tester.tap(named(name));
    await tester.pump(kDoubleTapMinTime);
    await tap(tester, named(name));
    final edited = tester.widget<TextField>(field).controller!;
    expect(edited.selection.textInside(edited.text), name);
    expectOne(inSidebar('Trip'));
    await tester.enterText(field, 'Travel');
    await key(tester, LogicalKeyboardKey.escape);
    expect(stored(), name);
    expectOne(named(name));

    await key(tester, LogicalKeyboardKey.f2);
    await tester.enterText(field, 'Travel');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(stored(), 'Travel');

    await tap(tester, heading, buttons: kSecondaryButton);
    await tap(tester, find.text('Rename'));
    await tester.enterText(field, 'Work');
    await tap(tester, title);
    expect(stored(), 'Work');

    kit.fake.refuseKinds = {BridgeMutationKind.renameArea};
    await tester.tap(named('Work'));
    await tester.pump(kDoubleTapTimeout);
    await key(tester, LogicalKeyboardKey.f2);
    await tester.enterText(field, 'Home');
    await tap(tester, title);
    expectOne(named('Work'));
    expect(status(tester), contains('did not rename'));
  });
}
