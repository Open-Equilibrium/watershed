import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/workspace/history_dialog.dart';

import 'capabilities_kit.dart';
import 'focus_kit.dart';

String _titleText(WidgetTester tester) => tester
    .widget<EditableText>(
      inside(find.byKey(const Key('page-title')), find.byType(EditableText)),
    )
    .controller
    .text;

void main() {
  final kit = CapsKit();

  testWidgets('a refused description survives visiting another skill', (
    tester,
  ) async {
    await kit.show(tester);
    await tap(tester, inSidebar('budget-check'));
    final field = find.byKey(const Key('skill description'));
    kit.core.failures['capabilities_set_description'] = 'disk full';
    await tester.enterText(field, 'Use the annual forecast.');
    await key(tester, .tab);
    expectOne(find.textContaining('disk full'));
    expectOne(find.text('Use the annual forecast.'));
    kit.core.failures.clear();
    await tap(tester, inSidebar('release-notes'));
    await tap(tester, inSidebar('budget-check'));
    expectOne(find.text('Use the annual forecast.'));
    await tap(tester, field);
    await key(tester, .tab);
    expect(kit.workspace.pendingValues.drafts, isEmpty);
  });

  testWidgets('a skill folder expands to its files and its row opens '
      'SKILL.md', (tester) async {
    await kit.show(tester);
    expect(inSidebar('budget_check.py'), findsNothing);
    expectOne(find.bySemanticsLabel('budget-check, skill, collapsed'));

    await tester.tap(find.byTooltip('Show budget-check files'));
    await tester.pumpAndSettle();
    expect(inSidebar('budget_check.py'), findsOneWidget);
    expect(inSidebar('reference.md'), findsOneWidget);
    expectOne(find.bySemanticsLabel('scripts/budget_check.py in budget-check'));
    expectOne(find.bySemanticsLabel('budget-check, skill, expanded'));

    await tester.tap(inSidebar('budget-check'));
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: areaHeader, matching: find.text('Skills')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: areaHeader, matching: find.text('budget-check')),
      findsOneWidget,
    );
  });

  testWidgets('a title the model refuses stays as typed, with the reason under '
      'it until a name is accepted', (tester) async {
    await kit.show(tester);
    await tester.tap(inSidebar('General'));
    await tester.pumpAndSettle();
    final general = kit.core.idOf('General');
    await tester.enterText(find.byKey(const Key('page-title')), 'Code review');
    await tester.pumpAndSettle();
    expect(_titleText(tester), 'Code review');
    expect(find.text('Another instruction has that name.'), findsOneWidget);
    expect(inSidebar('General'), findsOneWidget);

    await tester.enterText(find.byKey(const Key('page-title')), 'Basics');
    await tester.pumpAndSettle();
    expect(find.text('Another instruction has that name.'), findsNothing);
    expect(kit.core.idOf('Basics'), general);
    expect(inSidebar('Basics'), findsOneWidget);
  });

  testWidgets('New instruction adds Untitled in name order with its title '
      'selected', (tester) async {
    await kit.show(tester);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Capabilities').first),
      isSemantics(isButton: true, isSelected: true),
    );
    await tester.tap(find.byTooltip('New instruction'));
    await tester.pumpAndSettle();
    expect(kit.core.changes, ['capabilities_new_instruction']);
    expect(
      tester.getTopLeft(inSidebar('Untitled')).dy,
      greaterThan(tester.getTopLeft(inSidebar('General')).dy),
    );
    expect(
      tester.getTopLeft(inSidebar('Untitled')).dy,
      lessThan(tester.getTopLeft(inSidebar('Writing style')).dy),
    );
    final title = tester.widget<EditableText>(
      inside(find.byKey(const Key('page-title')), find.byType(EditableText)),
    );
    expect(title.focusNode.hasFocus, isTrue);
    expect(
      title.controller.selection,
      const TextSelection(baseOffset: 0, extentOffset: 8),
    );
    expect(metaOf(tester), startsWith('Instruction · 3rd of 4 in'));
  });

  testWidgets('a skill keeps the description typed', (tester) async {
    await kit.show(tester);
    await tap(tester, inSidebar('budget-check'));
    final field = find.byKey(const Key('skill description'));
    final skill = kit.core.skillNamed('budget-check');
    await kit.caps.setDescription(skill.id, 'Changed outside');
    await tester.pumpAndSettle();
    expectOne(find.text('Changed outside'));
    kit.core.failures['capabilities_set_description'] = 'disk full';
    await tester.enterText(field, 'Checks\nbudgets.');
    await key(tester, .tab);
    expectOne(find.text('Checks\nbudgets.'));
    expectOne(find.textContaining('disk full'));
    kit.core.failures.clear();
    await tap(tester, field);
    await key(tester, .tab);
    expect(kit.core.skillNamed('budget-check').description, 'Checks budgets.');
    await tester.enterText(field, '');
    await key(tester, .tab);
    expect(kit.core.skillNamed('budget-check').description, isEmpty);
  });

  testWidgets('no + adds anything before the take-over', (tester) async {
    await kit.show(
      tester,
      seed: false,
      seams: CapabilitySeams(firstOpen: () => const Text('first open')),
    );
    expect(
      find.byTooltip('Take over a host’s configuration first'),
      findsNWidgets(5),
    );
  });

  testWidgets('History in More actions opens Workspace History for the '
      'item', (tester) async {
    await kit.show(tester);
    await tester.tap(inSidebar('github'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(of: areaHeader, matching: find.byTooltip('More actions')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('History'));
    await tester.pumpAndSettle();
    expect(find.byType(HistoryDialog), findsOneWidget);
    expect(kit.workspace.history.value?.block, kit.core.idOf('github.json'));
  });
}
