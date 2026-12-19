import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/capabilities/sidebar.dart';
import 'package:liquid/src/controls.dart';

import 'capabilities_fake.dart';

Finder _inSidebar(String text) => find.descendant(
  of: find.byType(CapabilitiesSidebar),
  matching: find.text(text),
);

Finder _field(String label) => find.byKey(Key('$label field'));

Future<void> _pick(WidgetTester tester, String label) async {
  await tester.tap(find.text(label).last);
  await tester.pumpAndSettle();
}

Future<void> _folderMenu(WidgetTester tester, String skill) async {
  await tester.tap(_inSidebar(skill), buttons: kSecondaryButton);
  await tester.pumpAndSettle();
}

void main() {
  final kit = CapsKit();

  testWidgets('New skill… checks the name as typed and creates the skill', (
    tester,
  ) async {
    await kit.show(tester);
    await tester.tap(find.byTooltip('New skill…'));
    await tester.pumpAndSettle();
    expect(find.text('New skill'), findsOneWidget);
    expect(
      find.text(
        'Lowercase letters, numbers and hyphens, as Claude Code and Codex '
        'name skills.',
      ),
      findsOneWidget,
    );
    final create = find.widgetWithText(PrimaryButton, 'Create skill');
    expect(tester.widget<PrimaryButton>(create).onPressed, isNull);

    await tester.enterText(_field('Name'), 'Budget Check');
    await tester.enterText(_field('Description'), 'Checks budgets.');
    await tester.pumpAndSettle();
    expect(tester.widget<PrimaryButton>(create).onPressed, isNull);

    await tester.enterText(_field('Name'), 'cost-check');
    await tester.pumpAndSettle();
    await tester.tap(create);
    await tester.pumpAndSettle();
    expect(kit.api.calls, ['new skill cost-check: Checks budgets.']);
    expect(find.text('New skill'), findsNothing);
    expect(_inSidebar('cost-check'), findsOneWidget);
  });

  testWidgets('New MCP server… takes a name and Command or URL', (
    tester,
  ) async {
    await kit.show(tester);
    await tester.tap(find.byTooltip('New MCP server…'));
    await tester.pumpAndSettle();
    expect(find.text('New MCP server'), findsOneWidget);
    expect(find.text('.json'), findsOneWidget);
    expect(
      find.text(
        'Starts a program on each agent host and talks to it over '
        'stdio.',
      ),
      findsOneWidget,
    );
    await tester.enterText(_field('Name'), 'linear');
    await _pick(tester, 'URL');
    await tester.tap(find.widgetWithText(PrimaryButton, 'Create MCP server'));
    await tester.pumpAndSettle();
    expect(kit.api.calls, ['new MCP server linear URL']);
    expect(_inSidebar('linear.json'), findsOneWidget);
  });

  testWidgets('a skill folder’s menu adds a file inside the skill', (
    tester,
  ) async {
    await kit.show(tester);
    await _folderMenu(tester, 'budget-check');
    for (final item in ['Add file…', 'Rename…', 'History', 'Delete skill…']) {
      expect(find.text(item), findsOneWidget);
    }
    await _pick(tester, 'Add file…');
    expect(find.text('Add a file to budget-check'), findsOneWidget);
    await tester.enterText(_field('Path in the skill'), 'scripts/report.py');
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(PrimaryButton, 'Add file'));
    await tester.pumpAndSettle();
    expect(kit.api.calls, ['add file scripts/report.py to budget-check']);
    expect(_inSidebar('report.py'), findsOneWidget);
  });

  testWidgets('Rename… renames a skill through Capabilities', (tester) async {
    await kit.show(tester);
    await _folderMenu(tester, 'release-notes');
    await _pick(tester, 'Rename…');
    await tester.enterText(_field('Name'), 'changelog');
    await tester.tap(find.widgetWithText(PrimaryButton, 'Rename'));
    await tester.pumpAndSettle();
    expect(_inSidebar('changelog'), findsOneWidget);
    expect(_inSidebar('release-notes'), findsNothing);
  });

  testWidgets('deleting asks in the shared danger dialog and names the hosts', (
    tester,
  ) async {
    await kit.show(
      tester,
      seams: CapabilitySeams(
        hosts: () => const ['This Mac', 'Build server', 'Laptop'],
      ),
    );
    final writing = kit.api.idOf('Writing style');
    await tester.tap(_inSidebar('Writing style'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(
        of: find.byKey(const Key('capability header')),
        matching: find.byTooltip('More actions'),
      ),
    );
    await tester.pumpAndSettle();
    await _pick(tester, 'Delete instruction…');
    expect(
      find.text('Delete the instruction “Writing style”?'),
      findsOneWidget,
    );
    expect(
      find.text(
        'It leaves CLAUDE.md and AGENTS.md on This Mac, Build server and '
        'Laptop. History brings it back.',
      ),
      findsOneWidget,
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(kit.api.calls, isEmpty);

    await tester.tap(
      find.descendant(
        of: find.byKey(const Key('capability header')),
        matching: find.byTooltip('More actions'),
      ),
    );
    await tester.pumpAndSettle();
    await _pick(tester, 'Delete instruction…');
    await tester.tap(find.widgetWithText(DangerButton, 'Delete instruction'));
    await tester.pumpAndSettle();
    expect(kit.api.calls, ['delete $writing']);
    expect(_inSidebar('Writing style'), findsNothing);
  });

  testWidgets('Liquid’s skills offer neither a menu nor edits', (tester) async {
    await kit.show(tester);
    await _folderMenu(tester, 'liquid-apps');
    expect(find.text('Rename…'), findsNothing);
    expect(find.text('Delete skill…'), findsNothing);
    await tester.tap(_inSidebar('liquid-apps'));
    await tester.pumpAndSettle();
    final header = find.byKey(const Key('capability header'));
    expect(
      find.descendant(of: header, matching: find.byTooltip('More actions')),
      findsNothing,
    );
    expect(
      find.descendant(of: header, matching: find.text('Ask Tide')),
      findsNothing,
    );
    expect(find.text('# liquid-apps'), findsOneWidget);
  });
}
