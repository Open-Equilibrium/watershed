import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/controls.dart';

import 'capabilities_kit.dart';
import 'focus_kit.dart';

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
    expect(kit.core.skillNamed('cost-check').description, 'Checks budgets.');
    expect(find.text('New skill'), findsNothing);
    expect(inSidebar('cost-check'), findsOneWidget);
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

  testWidgets('deleting asks in the shared danger dialog and names the hosts', (
    tester,
  ) async {
    await kit.show(
      tester,
      seams: CapabilitySeams(
        hosts: () => const ['This Mac', 'Build server', 'Laptop'],
      ),
    );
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
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(kit.core.changes, isEmpty);

    await deleteInstruction();
    await tester.tap(find.widgetWithText(DangerButton, 'Delete'));
    await tester.pumpAndSettle();
    expect(kit.core.changes, ['capabilities_delete']);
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
    expect(find.textContaining('# Liquid Apps'), findsOneWidget);
  });

  testWidgets('a new skill keeps who calls it, and an added file its folder', (
    tester,
  ) async {
    await kit.show(tester);
    await tap(tester, find.byTooltip('New skill or folder'));
    await _pick(tester, 'New skill…');
    await tester.enterText(field('Name'), 'ship');
    await typeInto(tester, field('Description'), 'Ships it.');
    await _pick(tester, 'I call it with /ship');
    await tap(tester, find.widgetWithText(PrimaryButton, 'Create skill'));
    expect(kit.core.skillNamed('ship').byName, isTrue);

    await _folderMenu(tester, 'budget-check');
    await _pick(tester, 'Add file…');
    await typeInto(tester, field('Path in the skill'), 'scripts/report.py');
    await tap(tester, find.widgetWithText(PrimaryButton, 'Add file'));
    expect(
      kit.core.skillNamed('budget-check').files.map((file) => file.name),
      contains('scripts/report.py'),
    );
  });

  testWidgets('a taken MCP server name is refused, new or renamed', (
    tester,
  ) async {
    await kit.show(tester);
    final taken = find.text('Another MCP server has that name.');
    await tap(tester, find.byTooltip('New MCP server…'));
    await typeInto(tester, field('Name'), 'github');
    expectOne(taken);
    await key(tester, .escape);
    await _folderMenu(tester, 'github');
    await _pick(tester, 'Rename…');
    await typeInto(tester, field('Name'), 'calendar');
    expectOne(taken);
  });
}
