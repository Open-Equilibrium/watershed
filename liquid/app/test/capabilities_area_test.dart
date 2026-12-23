import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/rail.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/capabilities/sidebar.dart';
import 'package:liquid/src/workspace/history_dialog.dart';

import 'capabilities_kit.dart';
import 'focus_kit.dart';

String _titleText(WidgetTester tester) => tester
    .widget<EditableText>(
      find.descendant(
        of: find.byKey(const Key('page-title')),
        matching: find.byType(EditableText),
      ),
    )
    .controller
    .text;

Future<void> _focusRow(WidgetTester tester, String name) async {
  await tester.tap(inSidebar(name));
  await tester.pumpAndSettle();
}

void main() {
  final kit = CapsKit();

  testWidgets('the hammer sits above the gear, opens the Area and marks '
      'itself', (tester) async {
    await kit.show(tester, open: false);
    final hammer = find.byTooltip('Capabilities');
    final gear = find.byTooltip('Settings');
    expect(tester.getCenter(hammer).dy, lessThan(tester.getCenter(gear).dy));
    expect(
      tester.getCenter(hammer).dy,
      greaterThan(tester.getCenter(find.bySemanticsLabel('Messages')).dy),
    );
    expect(find.byType(CapabilitiesSidebar), findsNothing);

    await tester.tap(hammer);
    await tester.pumpAndSettle();
    expect(find.byType(CapabilitiesSidebar), findsOneWidget);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Capabilities').first),
      isSemantics(isButton: true, isSelected: true),
    );
    expect(
      tester.getSemantics(find.bySemanticsLabel('Library')),
      isSemantics(isSelected: false),
    );
  });

  testWidgets('Tab goes Library, Messages, Capabilities, Settings in the '
      'rail', (tester) async {
    await kit.show(tester, open: false);
    final rail = find.byType(Rail);
    final order = <String>[];
    for (var press = 0; press < 40 && order.length < 4; press++) {
      await tester.sendKeyEvent(.tab);
      await tester.pumpAndSettle();
      final focused = FocusManager.instance.primaryFocus?.context;
      if (focused == null ||
          find
              .descendant(of: rail, matching: find.byWidget(focused.widget))
              .evaluate()
              .isEmpty) {
        continue;
      }
      final label = find
          .ancestor(
            of: find.byWidget(focused.widget),
            matching: find.byType(Semantics),
          )
          .evaluate()
          .map((element) => (element.widget as Semantics).properties.label)
          .nonNulls
          .firstOrNull;
      if (label != null && !order.contains(label)) order.add(label);
    }
    expect(order, ['Library', 'Messages', 'Capabilities', 'Settings']);
  });

  testWidgets('a skill folder expands to its files and its row opens '
      'SKILL.md', (tester) async {
    await kit.show(tester);
    expect(inSidebar('budget_check.py'), findsNothing);
    expect(
      find.bySemanticsLabel('budget-check, skill, collapsed'),
      findsOneWidget,
    );

    await tester.tap(find.byTooltip('Show budget-check files'));
    await tester.pumpAndSettle();
    expect(inSidebar('budget_check.py'), findsOneWidget);
    expect(inSidebar('reference.md'), findsOneWidget);
    expect(
      find.bySemanticsLabel('scripts/budget_check.py in budget-check'),
      findsOneWidget,
    );
    expect(
      find.bySemanticsLabel('budget-check, skill, expanded'),
      findsOneWidget,
    );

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

  testWidgets('↑ ↓ move through rows, ⏎ opens one and → ← open and close a '
      'folder', (tester) async {
    await kit.show(tester);
    await _focusRow(tester, 'Writing style');

    await tester.sendKeyEvent(.arrowDown);
    await tester.sendKeyEvent(.arrowLeft);
    await tester.pumpAndSettle();
    expect(inSidebar('liquid-apps'), findsNothing);
    await tester.sendKeyEvent(.arrowDown);
    await tester.pumpAndSettle();
    expect(
      FocusManager.instance.primaryFocus?.debugLabel,
      'Capability ${kit.core.idOf('budget-check')}',
    );

    await tester.sendKeyEvent(.arrowRight);
    await tester.pumpAndSettle();
    expect(inSidebar('budget_check.py'), findsOneWidget);

    await tester.sendKeyEvent(.arrowDown);
    await tester.sendKeyEvent(.arrowDown);
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: areaHeader, matching: find.text('budget_check.py')),
      findsOneWidget,
    );

    await tester.sendKeyEvent(.arrowLeft);
    await tester.pumpAndSettle();
    expect(inSidebar('budget_check.py'), findsOneWidget);
    await tester.sendKeyEvent(.arrowLeft);
    await tester.pumpAndSettle();
    expect(inSidebar('budget_check.py'), findsNothing);

    await tester.sendKeyEvent(.arrowUp);
    await tester.sendKeyEvent(.arrowUp);
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: areaHeader, matching: find.text('Writing style')),
      findsOneWidget,
    );
  });

  testWidgets('an instruction opens as a Page with its breadcrumb and says '
      'where it ends up', (tester) async {
    await kit.show(tester);
    await tester.tap(inSidebar('Code review'));
    await tester.pumpAndSettle();
    for (final crumb in ['Capabilities', 'Instructions', 'Code review']) {
      expect(
        find.descendant(of: areaHeader, matching: find.text(crumb)),
        findsOneWidget,
      );
    }
    expect(find.byTooltip('More actions'), findsWidgets);
    expect(
      find.descendant(of: areaHeader, matching: find.text('Ask Tide')),
      findsOneWidget,
    );
    expect(
      metaOf(tester),
      editedByYou('Instruction · 1st of 3 in CLAUDE.md and AGENTS.md'),
    );
    expect(_titleText(tester), 'Code review');

    await tester.tap(inSidebar('Writing style'));
    await tester.pumpAndSettle();
    expect(metaOf(tester), startsWith('Instruction · 3rd of 3 in'));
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

  testWidgets('the list reads again when the model announces a Capabilities '
      'change', (tester) async {
    await kit.show(tester);
    kit.core.addServer('deploy');
    await tester.pumpAndSettle();
    expect(inSidebar('deploy'), findsOneWidget);
  });

  testWidgets('New instruction adds Untitled in name order with its title '
      'selected', (tester) async {
    await kit.show(tester);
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
      find.descendant(
        of: find.byKey(const Key('page-title')),
        matching: find.byType(EditableText),
      ),
    );
    expect(title.focusNode.hasFocus, isTrue);
    expect(
      title.controller.selection,
      const TextSelection(baseOffset: 0, extentOffset: 8),
    );
    expect(metaOf(tester), startsWith('Instruction · 3rd of 4 in'));
  });

  testWidgets('SKILL.md shows the name as written and its description under '
      'the metadata line', (tester) async {
    await kit.show(tester);
    await tester.tap(inSidebar('budget-check'));
    await tester.pumpAndSettle();
    expect(metaOf(tester), editedByYou('Skill · SKILL.md'));
    final description = find.byKey(const Key('skill description'));
    expect(
      tester.widget<TextField>(description).controller!.text,
      'Flags a milestone over budget.',
    );
    await tester.enterText(description, 'Checks budgets.');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(kit.core.skillNamed('budget-check').description, 'Checks budgets.');
  });

  testWidgets('a script opens on its own surface with its path in the '
      'skill', (tester) async {
    await kit.show(tester);
    await tester.tap(find.byTooltip('Show budget-check files'));
    await tester.pumpAndSettle();
    await tester.tap(inSidebar('budget_check.py'));
    await tester.pumpAndSettle();
    expect(
      metaOf(tester),
      editedByYou('scripts/budget_check.py in budget-check · Python'),
    );
    for (final crumb in ['Capabilities', 'budget-check', 'budget_check.py']) {
      expect(
        find.descendant(of: areaHeader, matching: find.text(crumb)),
        findsOneWidget,
      );
    }
    final editor = find.byKey(const Key('capability code'));
    expect(codeIn(tester, editor).text, 'import sys\n');
    await enterCode(tester, editor, 'import os\n');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(kit.core.codeOf('scripts/budget_check.py'), 'import os\n');
  });

  testWidgets('an MCP server says where it goes', (tester) async {
    await kit.show(tester);
    await tester.tap(inSidebar('github'));
    await tester.pumpAndSettle();
    expect(metaOf(tester), editedByYou('MCP server'));
  });

  testWidgets('the first-open seam replaces the content and dims the + '
      'keys', (tester) async {
    await kit.show(
      tester,
      seed: false,
      seams: CapabilitySeams(firstOpen: () => const Text('first open')),
    );
    expect(find.text('first open'), findsOneWidget);
    expect(inSidebar('No instructions yet'), findsOneWidget);
    expect(inSidebar('No MCP servers yet'), findsOneWidget);
    expect(
      find.byTooltip('Take over a host’s configuration first'),
      findsNWidgets(5),
    );
    await tester.tap(
      find.byTooltip('Take over a host’s configuration first').first,
    );
    await tester.pumpAndSettle();
    expect(kit.core.changes, isEmpty);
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
