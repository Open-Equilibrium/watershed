import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/capabilities/sidebar_row.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/capability_sets.dart';

import 'capabilities_workspace_fake.dart';
import 'focus_kit.dart';

Future<void> _menu(WidgetTester tester, String row) =>
    tap(tester, inSidebar(row), buttons: kSecondaryButton);

Future<void> _office(FakeCapabilities api) async {
  const kind = BridgeFolderKind.mcpServer;
  final folder = await api.capabilitiesNewFolder(kind: kind, name: 'Office');
  await api.capabilitiesMoveToFolder(
    item: api.idOf('calendar.json'),
    kind: kind,
    folder: folder,
  );
}

void main() {
  final kit = CapsKit();

  Future<void> catalog(FakeCapabilities api) async {
    await api.seedSets();
    api
      ..write('release-notes', 'Run `gh pr list`, never `ghost`.')
      ..callByName('release-notes');
    await api.capabilitiesNewCli(
      name: 'gh',
      command: 'gh',
      description: 'GitHub',
    );
    await api.capabilitiesNewCli(
      name: 'sync_invoices.sh',
      command: '~/bin/sync_invoices.sh',
      description: 'Copies invoices to the budget Table.',
    );
    api.edited[api.clis.keys.first] = byMara();
    api.calls.clear();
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
    expect(kit.api.exports, 0);
    await kit.api.capabilitiesNewCli(
      name: 'gh',
      command: 'gh',
      description: '',
    );
    await kit.caps.load();
    await tester.pumpAndSettle();
    expect(kit.api.exports, 1);
  });

  testWidgets('folders hold entries of one section and keep them when they '
      'go', (tester) async {
    await kit.show(tester, arrange: catalog);
    await tap(tester, find.byTooltip('New skill or folder'));
    await tap(tester, find.text('New folder…'));
    await typeInto(tester, field('Name'), 'Finance');
    await tap(tester, find.widgetWithText(PrimaryButton, 'Create folder'));
    expect(kit.api.calls, ['new folder Finance for skill']);

    await _menu(tester, 'budget-check');
    await tap(tester, find.text('Move to folder'));
    await tap(tester, find.text('Finance').last);
    expect(kit.api.calls.last, endsWith('to Finance'));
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
    expect(kit.api.folders, isEmpty);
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
      await key(tester, LogicalKeyboardKey.escape);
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
      arrange: (api) async {
        calendar = api.idOf('calendar.json');
        await _office(api);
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
    expect(kit.api.calls.last, 'new CLI stripe: stripe');
    expect(metaOf(tester), 'CLI · no skill names it');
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
    expect(kit.api.calls.last, 'edit CLI stripe: /opt/bin/stripe');
    expectOne(find.text('/opt/bin/stripe'));

    await tap(tester, inSidebar('gh'));
    expect(metaOf(tester), endsWith(' · edited 11:20 by Mara'));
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
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    await _menu(tester, 'sync_invoices.sh');
    expectOne(find.text('Copy name'));
    await tap(tester, find.text('Make a skill with Tide', findRichText: true));
    expect(kit.api.calls, [
      'new skill sync-invoices: Copies invoices to the budget Table.',
    ]);
    expect(
      asked.single,
      allOf(
        contains('[sync-invoices](liquid://page/'),
        contains('`~/bin/sync_invoices.sh`'),
      ),
    );
    expect(kit.caps.selected.value, kit.api.idOf('sync-invoices'));
  });

  testWidgets('“prompt” and “command” find every skill in the Command Center, '
      'the ones called by name first', (tester) async {
    await kit.show(tester, arrange: catalog);
    Finder inBar(String text) => inCommandCenter(find.text(text));
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyK);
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
    expect(kit.caps.selected.value, kit.api.idOf('release-notes'));
  });

  testWidgets('a description in the Command Center uses the free width', (
    tester,
  ) async {
    const said =
        'Turns the merged pull requests since the last tag into '
        'notes for customers.';
    await kit.show(
      tester,
      arrange: (api) async {
        await api.capabilitiesNewSkill(
          name: 'notes',
          description: said,
          byName: false,
        );
      },
    );
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyK);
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
      arrange: (api) async {
        await catalog(api);
        await _office(api);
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
