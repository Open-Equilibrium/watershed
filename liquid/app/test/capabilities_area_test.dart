import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/rail.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/capabilities/sidebar.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/history_dialog.dart';

import 'capabilities_fake.dart';

Finder _inSidebar(String text) => find.descendant(
  of: find.byType(CapabilitiesSidebar),
  matching: find.text(text),
);

Finder _header() => find.byKey(const Key('capability header'));

String _meta(WidgetTester tester) => tester
    .widget<Text>(find.byKey(const Key('capability meta')))
    .textSpan!
    .toPlainText();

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
  await tester.tap(_inSidebar(name));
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
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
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

  testWidgets('the sidebar lists Instructions, Skills and MCP servers in '
      'name order with Liquid’s skills locked', (tester) async {
    await kit.show(tester);
    double top(String text) => tester.getTopLeft(_inSidebar(text)).dy;
    final order = [
      'Instructions',
      'Code review',
      'General',
      'Writing style',
      'Skills',
      'budget-check',
      'release-notes',
      'liquid-apps',
      'liquid-tables',
      'liquid-workspace',
      'MCP servers',
      'calendar.json',
      'github.json',
    ];
    for (var at = 1; at < order.length; at++) {
      expect(
        top(order[at]),
        greaterThan(top(order[at - 1])),
        reason: order[at],
      );
    }
    expect(_inSidebar('Liquid'), findsNWidgets(3));
    expect(
      find.bySemanticsLabel('liquid-apps, Liquid’s skill, read-only'),
      findsOneWidget,
    );
    expect(find.byTooltip('New instruction'), findsOneWidget);
    expect(find.byTooltip('New skill…'), findsOneWidget);
    expect(find.byTooltip('New MCP server…'), findsOneWidget);
    expect(_inSidebar('Code review'), findsOneWidget);
    expect(find.text('Code review', skipOffstage: false), findsWidgets);
  });

  testWidgets('a skill folder expands to its files and its row opens '
      'SKILL.md', (tester) async {
    await kit.show(tester);
    expect(_inSidebar('budget_check.py'), findsNothing);
    expect(
      find.bySemanticsLabel('budget-check, skill, collapsed'),
      findsOneWidget,
    );

    await tester.tap(find.byTooltip('Show budget-check files'));
    await tester.pumpAndSettle();
    expect(_inSidebar('budget_check.py'), findsOneWidget);
    expect(_inSidebar('reference.md'), findsOneWidget);
    expect(
      find.bySemanticsLabel('scripts/budget_check.py in budget-check'),
      findsOneWidget,
    );
    expect(
      find.bySemanticsLabel('budget-check, skill, expanded'),
      findsOneWidget,
    );

    await tester.tap(_inSidebar('budget-check'));
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: _header(), matching: find.text('Skills')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: _header(), matching: find.text('budget-check')),
      findsOneWidget,
    );
  });

  testWidgets('↑ ↓ move through rows, ⏎ opens one and → ← open and close a '
      'folder', (tester) async {
    await kit.show(tester);
    await _focusRow(tester, 'Writing style');

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pumpAndSettle();
    expect(
      FocusManager.instance.primaryFocus?.debugLabel,
      'Capability ${kit.api.idOf('budget-check')}',
    );

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    expect(_inSidebar('budget_check.py'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: _header(), matching: find.text('budget_check.py')),
      findsOneWidget,
    );

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await tester.pumpAndSettle();
    expect(_inSidebar('budget_check.py'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await tester.pumpAndSettle();
    expect(_inSidebar('budget_check.py'), findsNothing);

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: _header(), matching: find.text('Writing style')),
      findsOneWidget,
    );
  });

  testWidgets('an instruction opens as a Page with its breadcrumb and says '
      'where it ends up', (tester) async {
    await kit.show(tester);
    await tester.tap(_inSidebar('Code review'));
    await tester.pumpAndSettle();
    for (final crumb in ['Capabilities', 'Instructions', 'Code review']) {
      expect(
        find.descendant(of: _header(), matching: find.text(crumb)),
        findsOneWidget,
      );
    }
    expect(find.byTooltip('More actions'), findsWidgets);
    expect(
      find.descendant(of: _header(), matching: find.text('Ask Tide')),
      findsOneWidget,
    );
    expect(
      _meta(tester),
      'Instruction · 1st of 3 in CLAUDE.md and AGENTS.md · '
      'edited 11:20 by Mara',
    );
    expect(
      tester
          .widget<EditableText>(
            find.descendant(
              of: find.byKey(const Key('page-title')),
              matching: find.byType(EditableText),
            ),
          )
          .controller
          .text,
      'Code review',
    );

    await tester.tap(_inSidebar('Writing style'));
    await tester.pumpAndSettle();
    expect(_meta(tester), startsWith('Instruction · 3rd of 3 in'));
  });

  testWidgets('the title renames the instruction through Capabilities', (
    tester,
  ) async {
    await kit.show(tester);
    await tester.tap(_inSidebar('General'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('page-title')), 'Basics');
    await tester.pumpAndSettle();
    expect(kit.api.calls, contains('rename ${kit.api.idOf('Basics')} Basics'));
    expect(_inSidebar('Basics'), findsOneWidget);
  });

  testWidgets('a title the model refuses stays as typed, with the reason under '
      'it until a name is accepted', (tester) async {
    await kit.show(tester);
    await tester.tap(_inSidebar('General'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('page-title')), 'Code review');
    await tester.pumpAndSettle();
    expect(_titleText(tester), 'Code review');
    expect(find.text('Another instruction has that name.'), findsOneWidget);
    expect(_inSidebar('General'), findsOneWidget);

    await tester.enterText(find.byKey(const Key('page-title')), 'Basics');
    await tester.pumpAndSettle();
    expect(find.text('Another instruction has that name.'), findsNothing);
    expect(_inSidebar('Basics'), findsOneWidget);
  });

  testWidgets('the list reads again when the model announces a Capabilities '
      'change', (tester) async {
    await kit.show(tester);
    kit.api.mcp['deploy'] = 'deploy.json';
    kit.fake.announce(
      const BridgeResource(kind: BridgeResourceKind.capabilities),
    );
    await tester.pumpAndSettle();
    expect(_inSidebar('deploy.json'), findsOneWidget);
  });

  testWidgets('New instruction adds Untitled in name order with its title '
      'selected', (tester) async {
    await kit.show(tester);
    await tester.tap(find.byTooltip('New instruction'));
    await tester.pumpAndSettle();
    expect(kit.api.calls, ['new instruction']);
    expect(
      tester.getTopLeft(_inSidebar('Untitled')).dy,
      greaterThan(tester.getTopLeft(_inSidebar('General')).dy),
    );
    expect(
      tester.getTopLeft(_inSidebar('Untitled')).dy,
      lessThan(tester.getTopLeft(_inSidebar('Writing style')).dy),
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
    expect(_meta(tester), startsWith('Instruction · 3rd of 4 in'));
  });

  testWidgets('SKILL.md shows the name as written and its description under '
      'the metadata line', (tester) async {
    await kit.show(tester);
    await tester.tap(_inSidebar('budget-check'));
    await tester.pumpAndSettle();
    expect(_meta(tester), 'Skill · SKILL.md · edited 11:20 by Mara');
    final description = find.byKey(const Key('skill description'));
    expect(
      tester.widget<TextField>(description).controller!.text,
      'Flags a milestone over budget.',
    );
    await tester.enterText(description, 'Checks budgets.');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(kit.api.calls, ['describe budget-check: Checks budgets.']);
  });

  testWidgets('a TOML file names its language', (tester) async {
    await kit.show(tester);
    await kit.api.capabilitiesAddSkillFile(
      skill: kit.api.idOf('budget-check'),
      path: 'config.toml',
    );
    await kit.caps.load();
    await tester.tap(find.byTooltip('Show budget-check files'));
    await tester.pumpAndSettle();
    await tester.tap(_inSidebar('config.toml'));
    await tester.pumpAndSettle();
    expect(_meta(tester), 'config.toml in budget-check · TOML · new');
  });

  testWidgets('a script opens on its own surface with its path in the '
      'skill', (tester) async {
    await kit.show(tester);
    await tester.tap(find.byTooltip('Show budget-check files'));
    await tester.pumpAndSettle();
    await tester.tap(_inSidebar('budget_check.py'));
    await tester.pumpAndSettle();
    expect(
      _meta(tester),
      'scripts/budget_check.py in budget-check · Python · '
      'edited 11:20 by Mara',
    );
    for (final crumb in ['Capabilities', 'budget-check', 'budget_check.py']) {
      expect(
        find.descendant(of: _header(), matching: find.text(crumb)),
        findsOneWidget,
      );
    }
    final editor = find.byKey(const Key('capability code'));
    expect(tester.widget<TextField>(editor).controller!.text, 'import sys\n');
    await tester.enterText(editor, 'import os\n');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(
      kit.api.code[kit.api.idOf('scripts/budget_check.py')],
      'import os\n',
    );
  });

  testWidgets('an MCP server says where it goes', (tester) async {
    await kit.show(tester);
    await tester.tap(_inSidebar('github.json'));
    await tester.pumpAndSettle();
    expect(
      _meta(tester),
      'MCP server · Claude Code and Codex · edited 11:20 by Mara',
    );
  });

  testWidgets('the seams render where they are given', (tester) async {
    await kit.show(
      tester,
      seams: CapabilitySeams(
        hostPart: (id) => Text('host part $id'),
        rowMark: (id) => 'Differs',
        sidebarFoot: () => const Text('Agent hosts foot'),
        checkSlot: (id) => Text('check $id'),
        codeEditor: (id, name) => Text('editor $name'),
      ),
    );
    final github = kit.api.idOf('github.json');
    expect(find.text('Agent hosts foot'), findsOneWidget);
    expect(_inSidebar('Differs'), findsWidgets);

    await tester.tap(_inSidebar('github.json'));
    await tester.pumpAndSettle();
    expect(find.text('host part $github'), findsOneWidget);
    expect(find.text('check $github'), findsOneWidget);
    expect(find.text('editor github.json'), findsOneWidget);
    expect(find.byKey(const Key('capability code')), findsNothing);
  });

  testWidgets('the first-open seam replaces the content and dims the + '
      'keys', (tester) async {
    await kit.show(
      tester,
      seed: false,
      seams: CapabilitySeams(firstOpen: () => const Text('first open')),
    );
    expect(find.text('first open'), findsOneWidget);
    expect(_inSidebar('No instructions yet'), findsOneWidget);
    expect(_inSidebar('No MCP servers yet'), findsOneWidget);
    expect(
      find.byTooltip('Take over a host’s configuration first'),
      findsNWidgets(3),
    );
    await tester.tap(
      find.byTooltip('Take over a host’s configuration first').first,
    );
    await tester.pumpAndSettle();
    expect(kit.api.calls, isEmpty);
  });

  testWidgets('History in More actions opens Workspace History for the '
      'item', (tester) async {
    await kit.show(tester);
    await tester.tap(_inSidebar('github.json'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(of: _header(), matching: find.byTooltip('More actions')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('History'));
    await tester.pumpAndSettle();
    expect(find.byType(HistoryDialog), findsOneWidget);
    expect(kit.workspace.history.value?.block, kit.api.idOf('github.json'));
  });
}
