import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'capabilities_workspace_fake.dart';

const _serverRule =
    'Up to 48 lowercase letters, numbers, - or _, starting with a letter';

Future<void> _pick(WidgetTester tester, String label) async {
  await tester.tap(find.text(label).last);
  await tester.pumpAndSettle();
}

Future<void> _folderMenu(WidgetTester tester, String skill) async {
  await tester.tap(inSidebar(skill), buttons: kSecondaryButton);
  await tester.pumpAndSettle();
}

void main() {
  final kit = CapsKit();

  testWidgets('New skill… checks the name as typed and creates the skill', (
    tester,
  ) async {
    await kit.show(tester);
    await tester.tap(find.byTooltip('New skill or folder'));
    await tester.pumpAndSettle();
    await _pick(tester, 'New skill…');
    expect(find.text('New skill'), findsOneWidget);
    expect(find.text('Lowercase letters, numbers and hyphens'), findsOneWidget);
    expect(find.text('Starts off in every set.'), findsOneWidget);
    final create = find.widgetWithText(PrimaryButton, 'Create skill');
    expect(tester.widget<PrimaryButton>(create).onPressed, isNull);

    await tester.enterText(field('Name'), 'Budget Check');
    await tester.enterText(field('Description'), 'Checks budgets.');
    await tester.pumpAndSettle();
    expect(tester.widget<PrimaryButton>(create).onPressed, isNull);

    await tester.enterText(field('Name'), 'budget-check');
    await tester.pumpAndSettle();
    expect(find.text('Another skill has that name.'), findsOneWidget);
    expect(tester.widget<PrimaryButton>(create).onPressed, isNull);

    await tester.enterText(field('Name'), 'cost-check');
    await tester.pumpAndSettle();
    await tester.tap(create);
    await tester.pumpAndSettle();
    expect(kit.api.calls, ['new skill cost-check: Checks budgets.']);
    expect(find.text('New skill'), findsNothing);
    expect(inSidebar('cost-check'), findsOneWidget);
  });

  testWidgets('a skill can be made for only the person to call, and its page '
      'changes that', (tester) async {
    await kit.show(tester);
    await tester.tap(find.byTooltip('New skill or folder'));
    await tester.pumpAndSettle();
    await _pick(tester, 'New skill…');
    expect(find.text('I call it with /name'), findsOneWidget);
    expect(
      tester.getSemantics(find.byKey(const Key('how used false'))),
      isSemantics(isInMutuallyExclusiveGroup: true, isChecked: true),
    );
    await tester.enterText(field('Name'), 'ship');
    await tester.enterText(field('Description'), 'Ships it.');
    await tester.pumpAndSettle();
    await _pick(tester, 'I call it with /ship');
    expect(tester.widget<TextField>(field('Name')).decoration!.prefixText, '/');
    await tester.tap(find.widgetWithText(PrimaryButton, 'Create skill'));
    await tester.pumpAndSettle();
    expect(kit.caps.tree.value!.skills.last.byName, isTrue);
    expect(inSidebar('/ship'), findsOneWidget);

    await _pick(tester, 'I call it with /ship');
    expect(kit.api.calls, ['new skill ship: Ships it.']);
    await _pick(tester, 'Agent uses it when needed');
    expect(kit.api.calls.last, 'ship when needed');
    expect(inSidebar('ship'), findsOneWidget);
  });

  testWidgets('New MCP server… takes a name and Command or URL', (
    tester,
  ) async {
    await kit.show(tester);
    await tester.tap(find.byTooltip('New MCP server…'));
    await tester.pumpAndSettle();
    expect(find.text('New MCP server'), findsOneWidget);
    expect(
      find.text(
        'Starts a program on each agent host and talks to it over '
        'stdio.',
      ),
      findsOneWidget,
    );
    final create = find.widgetWithText(PrimaryButton, 'Create MCP server');
    expect(find.text(_serverRule), findsOneWidget);
    for (final (typed, problem) in [
      ('Linear', _serverRule),
      ('9lives', _serverRule),
      ('a' * 49, _serverRule),
      ('github', 'Another MCP server has that name.'),
    ]) {
      await tester.enterText(field('Name'), typed);
      await tester.pumpAndSettle();
      expect(
        tester.widget<Text>(find.text(problem)).style!.color,
        WsPalette.light.danger,
      );
      expect(tester.widget<PrimaryButton>(create).onPressed, isNull);
    }
    await tester.enterText(field('Name'), 'linear');
    await _pick(tester, 'URL');
    await tester.tap(find.widgetWithText(PrimaryButton, 'Create MCP server'));
    await tester.pumpAndSettle();
    expect(kit.api.calls, ['new MCP server linear URL']);
    expect(inSidebar('linear'), findsOneWidget);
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
    await tester.enterText(field('Path in the skill'), 'scripts/report.py');
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(PrimaryButton, 'Add file'));
    await tester.pumpAndSettle();
    expect(kit.api.calls, ['add file scripts/report.py to budget-check']);
    expect(inSidebar('report.py'), findsOneWidget);
  });

  testWidgets('Rename… renames a skill through Capabilities', (tester) async {
    await kit.show(tester);
    await _folderMenu(tester, 'release-notes');
    await _pick(tester, 'Rename…');
    await tester.enterText(field('Name'), 'changelog');
    await tester.tap(find.widgetWithText(PrimaryButton, 'Rename'));
    await tester.pumpAndSettle();
    expect(inSidebar('changelog'), findsOneWidget);
    expect(inSidebar('release-notes'), findsNothing);
  });

  testWidgets('Rename… checks the name of a skill or MCP server as typed', (
    tester,
  ) async {
    await kit.show(tester);
    final rename = find.widgetWithText(PrimaryButton, 'Rename');
    for (final (item, refused, problem) in [
      ('release-notes', 'Release', 'Lowercase letters, numbers and hyphens'),
      ('release-notes', 'budget-check', 'Another skill has that name.'),
      ('github', 'GitHub', _serverRule),
      ('github', 'calendar', 'Another MCP server has that name.'),
    ]) {
      await _folderMenu(tester, item);
      await _pick(tester, 'Rename…');
      await tester.enterText(field('Name'), refused);
      await tester.pumpAndSettle();
      expect(find.text(problem), findsOneWidget);
      expect(tester.widget<PrimaryButton>(rename).onPressed, isNull);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
    }
    expect(kit.api.calls, isEmpty);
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
    await tester.tap(inSidebar('Writing style'));
    await tester.pumpAndSettle();
    Future<void> deleteInstruction() async {
      await tester.tap(
        find.descendant(
          of: find.byKey(const Key('capability header')),
          matching: find.byTooltip('More actions'),
        ),
      );
      await tester.pumpAndSettle();
      await _pick(tester, 'Delete instruction…');
    }

    await deleteInstruction();
    expect(
      find.text('Delete the instruction “Writing style”?'),
      findsOneWidget,
    );
    expect(
      find.text(
        'It leaves CLAUDE.md and AGENTS.md on This Mac, Build server and '
        'Laptop.',
      ),
      findsOneWidget,
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(kit.api.calls, isEmpty);

    await deleteInstruction();
    await tester.tap(find.widgetWithText(DangerButton, 'Delete'));
    await tester.pumpAndSettle();
    expect(kit.api.calls, ['delete $writing']);
    expect(inSidebar('Writing style'), findsNothing);
  });

  testWidgets('Liquid’s skills offer neither a menu nor edits', (tester) async {
    await kit.show(tester);
    await _folderMenu(tester, 'liquid-apps');
    expect(find.text('Rename…'), findsNothing);
    expect(find.text('Delete skill…'), findsNothing);
    await tester.tap(inSidebar('liquid-apps'));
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
