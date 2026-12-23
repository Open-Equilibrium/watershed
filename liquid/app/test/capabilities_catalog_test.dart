import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/capabilities/sidebar_row.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/capability_sets.dart';

import 'capabilities_kit.dart';
import 'core_workspace.dart';
import 'focus_kit.dart';

Future<void> _menu(WidgetTester tester, String row) =>
    tap(tester, inSidebar(row), buttons: kSecondaryButton);

void _office(CoreWorkspace core) {
  const kind = BridgeFolderKind.mcpServer;
  final folder = core.now(
    (bridge) => bridge.capabilitiesNewFolder(kind: kind, name: 'Office'),
  );
  core.now(
    (bridge) => bridge.capabilitiesMoveToFolder(
      item: core.idOf('calendar.json'),
      kind: kind,
      folder: folder,
    ),
  );
}

void main() {
  final kit = CapsKit();

  void catalog(CoreWorkspace core) {
    core
      ..seedSets()
      ..writeInto('release-notes', 'Run `gh pr list`, never `ghost`.')
      ..now(
        (bridge) => bridge.capabilitiesSetByName(
          skill: core.idOf('release-notes'),
          byName: true,
        ),
      )
      ..addCli('gh', 'gh', 'GitHub')
      ..addCli(
        'sync_invoices.sh',
        '~/bin/sync_invoices.sh',
        'Copies invoices to the budget Table.',
      );
  }

  testWidgets('the tree has its five sections in order and tells what a CLI '
      'has to do with skills', (tester) async {
    await kit.show(tester, arrange: catalog);
    final tops = [
      for (final text in [
        'Capability sets',
        'Hiring',
        'Everyday',
        'Instructions',
        'For every agent and project',
        'Code review',
        'General',
        'Skills',
        'liquid-defaults',
        'liquid-apps',
        'liquid-workspace',
        'budget-check',
        '/release-notes',
        'MCP servers',
        'calendar',
        'github',
        'CLIs and scripts',
        'liq',
        'gh',
        'sync_invoices.sh',
      ])
        tester.getTopLeft(inSidebar(text)).dy,
    ];
    expect(tops, [...tops]..sort());
    expectOne(find.bySemanticsLabel('liquid-apps, Liquid’s skill, read-only'));
    expectOne(inSidebar('Default'));
    expectOne(inSidebar('reaches this Workspace'));
    expectOne(inSidebar('named by release-notes'));
    expectOne(inSidebar('no skill'));
  });

  testWidgets('the skills are read for the names of CLIs only when there are '
      'any', (tester) async {
    await kit.show(tester);
    expect(kit.core.called('capabilities_export'), isEmpty);
    kit.core.addCli('gh', 'gh', '');
    await tester.pumpAndSettle();
    expect(kit.core.called('capabilities_export'), hasLength(1));
  });

  testWidgets('folders hold entries of one section and keep them when they '
      'go', (tester) async {
    await kit.show(tester, arrange: catalog);
    await tap(tester, find.byTooltip('New skill or folder'));
    await tap(tester, find.text('New folder…'));
    await typeInto(tester, field('Name'), 'Finance');
    await tap(tester, find.widgetWithText(PrimaryButton, 'Create folder'));
    final finance = kit.core.tree.folders.single;
    expect((finance.name, finance.kind), ('Finance', BridgeFolderKind.skill));

    await _menu(tester, 'budget-check');
    await tap(tester, find.text('Move to folder'));
    await tap(tester, find.text('Finance').last);
    expect(kit.core.skillNamed('budget-check').folder, finance.id);
    expect(
      tester.getTopLeft(inSidebar('budget-check')).dx,
      greaterThan(tester.getTopLeft(inSidebar('Finance')).dx),
    );

    await tap(tester, inSidebar('Finance'));
    expectNone(inSidebar('budget-check'));
    expectOne(find.bySemanticsLabel('Finance, folder, collapsed'));

    await _menu(tester, 'Finance');
    await tap(tester, find.text('Delete folder…'));
    expectOne(find.text('Its entries stay, outside the folder.'));
    await tap(tester, find.widgetWithText(DangerButton, 'Delete'));
    expectOne(inSidebar('budget-check'));
    expect(kit.core.tree.folders, isEmpty);
  });

  testWidgets('Enter and Space on a row’s More open its menu and leave the '
      'row alone', (tester) async {
    await kit.show(tester, arrange: _office);
    final more = find.descendant(
      of: find.ancestor(
        of: inSidebar('Office'),
        matching: find.byType(CapabilitySideRow),
      ),
      matching: find.byType(MenuButton<VoidCallback>),
    );
    for (final press in [LogicalKeyboardKey.enter, LogicalKeyboardKey.space]) {
      await tabTo(tester, more);
      await key(tester, press);
      expectOne(find.text('Delete folder…'));
      await key(tester, .escape);
      expectNone(find.text('Delete folder…'));
      expectOne(inSidebar('calendar'));
    }
  });

  testWidgets('a closed folder says that an entry in it differs', (
    tester,
  ) async {
    late final String calendar;
    await kit.show(
      tester,
      seams: CapabilitySeams(
        rowMark: (id) => id == calendar ? 'Differs' : null,
      ),
      arrange: (core) {
        calendar = core.idOf('calendar.json');
        _office(core);
      },
    );
    double markTop() => tester.getCenter(inSidebar('Differs')).dy;
    double rowTop(String row) => tester.getCenter(inSidebar(row)).dy;
    expect(markTop(), rowTop('calendar'));
    await tap(tester, inSidebar('Office'));
    expect(markTop(), rowTop('Office'));
    expectOne(find.bySemanticsLabel('Office, folder, collapsed, differs'));
  });

  testWidgets('Liquid’s own entries offer no edits', (tester) async {
    await kit.show(tester, arrange: catalog);
    for (final own in ['liquid-defaults', 'liquid-apps', 'liq']) {
      await _menu(tester, own);
      expect(find.text('Rename…'), findsNothing, reason: own);
      expect(find.text('Edit…'), findsNothing, reason: own);
      expect(find.text('Move to folder'), findsNothing, reason: own);
    }
    await tap(tester, inSidebar('liq'));
    expect(metaOf(tester), 'CLI · Taught by Liquid’s skills');
    expectNone(moreActions);
    expectNone(find.text('Edit…'));
  });

  testWidgets('a CLI is added and edited by hand and promises nothing about '
      'access', (tester) async {
    await kit.show(tester, arrange: catalog);
    await tap(tester, find.byTooltip('Add CLI or script…'));
    await tester.enterText(field('Name'), 'stripe');
    await typeInto(tester, field('Command'), 'stripe');
    await tap(tester, find.widgetWithText(PrimaryButton, 'Add'));
    expect(kit.core.tree.clis.last.command, 'stripe');
    expect(metaOf(tester), editedByYou('CLI · no skill names it'));
    expectOne(
      find.text(
        'Sets don’t hold CLIs: an agent can run any CLI its account can '
        'reach.',
      ),
    );

    expect(
      tester.getTopLeft(find.text('Edit…')).dx,
      moreOrLessEquals(
        tester.getTopLeft(find.textContaining('Sets don’t hold CLIs')).dx,
        epsilon: 1,
      ),
    );
    await tap(tester, find.text('Edit…'));
    await typeInto(tester, field('Command'), '/opt/bin/stripe');
    await tap(tester, find.widgetWithText(PrimaryButton, 'Save'));
    expect(kit.core.tree.clis.last.command, '/opt/bin/stripe');
    expectOne(find.text('/opt/bin/stripe'));

    await tap(tester, inSidebar('gh'));
    expect(metaOf(tester), editedByYou('CLI · named by release-notes'));
    await _menu(tester, 'gh');
    await tap(tester, find.text('Delete CLI…'));
    expectOne(
      find.text(
        'It leaves this list, not the agent hosts. release-notes still '
        'names it.',
      ),
    );
  });

  testWidgets('Make a skill with Tide starts the skill and asks Tide to '
      'write it', (tester) async {
    final asked = <String>[];
    await kit.show(tester, arrange: catalog);
    kit.workspace.askTide = (request) async => asked.add(request);
    await _menu(tester, 'gh');
    expectNone(find.text('Make a skill with Tide', findRichText: true));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();

    await _menu(tester, 'sync_invoices.sh');
    expectOne(find.text('Copy name'));
    await tap(tester, find.text('Make a skill with Tide', findRichText: true));
    expect(kit.core.changes, ['capabilities_new_skill']);
    expect(
      kit.core.skillNamed('sync-invoices').description,
      'Copies invoices to the budget Table.',
    );
    expect(
      asked.single,
      allOf(
        contains('[sync-invoices](liquid://page/'),
        contains('`~/bin/sync_invoices.sh`'),
      ),
    );
    expect(kit.caps.selected.value, kit.core.idOf('sync-invoices'));
  });

  testWidgets('“prompt” and “command” find every skill in the Command Center, '
      'the ones called by name first', (tester) async {
    await kit.show(tester, arrange: catalog);
    Finder inBar(String text) => inCommandCenter(find.text(text));
    await chord(tester, .metaLeft, .keyK);
    for (final word in ['command', 'Prompt']) {
      await searchCommandCenter(tester, word);
      final tops = [
        for (final text in [
          'Skills',
          '/release-notes',
          'budget-check',
          'liquid-apps',
          'New skill…',
        ])
          tester.getTopLeft(inBar(text)).dy,
      ];
      expect(tops, [...tops]..sort());
      expectOne(inBar('Flags a milestone over budget.'));
    }
    await tap(tester, inBar('/release-notes'));
    expect(kit.caps.selected.value, kit.core.idOf('release-notes'));
  });

  testWidgets('a description in the Command Center uses the free width', (
    tester,
  ) async {
    const said =
        'Turns the merged pull requests since the last tag into '
        'notes for customers.';
    await kit.show(tester, arrange: (core) => core.addSkill('notes', said));
    await chord(tester, .metaLeft, .keyK);
    await searchCommandCenter(tester, 'prompt');
    final bar = find.byKey(const Key('command center'));
    final detail = tester.getRect(find.text(said));
    expect(detail.width, greaterThan(tester.getSize(bar).width * 0.7));
  });

  testWidgets('a folder of MCP servers groups them on a set’s page too', (
    tester,
  ) async {
    await kit.show(
      tester,
      arrange: (core) {
        catalog(core);
        _office(core);
      },
    );
    await tap(tester, inSidebar('Hiring'));
    final folder = find.text('Office').last;
    final calendar = find.bySemanticsLabel('calendar in Hiring');
    expectOne(folder);
    expect(
      tester.getTopLeft(calendar).dy,
      greaterThan(tester.getTopLeft(folder).dy),
    );
    expect(
      tester.getTopLeft(calendar).dy,
      lessThan(tester.getTopLeft(find.bySemanticsLabel('github in Hiring')).dy),
    );
  });
}
