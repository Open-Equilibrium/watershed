import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/capabilities/sidebar.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/capability_sets.dart';

import 'capabilities_workspace_fake.dart';

Finder _inSidebar(String text) => find.descendant(
  of: find.byType(CapabilitiesSidebar),
  matching: find.text(text),
);

Finder _field(String label) => find.byKey(Key('$label field'));

Future<void> _tap(WidgetTester tester, Finder target) async {
  await tester.tap(target);
  await tester.pumpAndSettle();
}

Future<void> _menu(WidgetTester tester, String row) async {
  await tester.tap(_inSidebar(row), buttons: kSecondaryButton);
  await tester.pumpAndSettle();
}

String _meta(WidgetTester tester) => tester
    .widget<Text>(find.byKey(const Key('capability meta')))
    .textSpan!
    .toPlainText();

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
        tester.getTopLeft(_inSidebar(text)).dy,
    ];
    expect(tops, [...tops]..sort());
    expect(
      find.bySemanticsLabel('liquid-apps, Liquid’s skill, read-only'),
      findsOneWidget,
    );
    expect(_inSidebar('Default'), findsOneWidget);
    expect(_inSidebar('reaches this Workspace'), findsOneWidget);
    expect(_inSidebar('named by release-notes'), findsOneWidget);
    expect(_inSidebar('no skill'), findsOneWidget);
  });

  testWidgets('folders hold entries of one section and keep them when they '
      'go', (tester) async {
    await kit.show(tester, arrange: catalog);
    await _tap(tester, find.byTooltip('New skill or folder'));
    await _tap(tester, find.text('New folder…'));
    await tester.enterText(_field('Name'), 'Finance');
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(PrimaryButton, 'Create folder'));
    expect(kit.api.calls, ['new folder Finance for skill']);

    await _menu(tester, 'budget-check');
    await _tap(tester, find.text('Move to folder'));
    await _tap(tester, find.text('Finance').last);
    expect(kit.api.calls.last, endsWith('to Finance'));
    expect(
      tester.getTopLeft(_inSidebar('budget-check')).dx,
      greaterThan(tester.getTopLeft(_inSidebar('Finance')).dx),
    );

    await _tap(tester, _inSidebar('Finance'));
    expect(_inSidebar('budget-check'), findsNothing);
    expect(find.bySemanticsLabel('Finance, folder, collapsed'), findsOneWidget);

    await _menu(tester, 'Finance');
    await _tap(tester, find.text('Delete folder…'));
    expect(find.text('Its entries stay, outside the folder.'), findsOneWidget);
    await _tap(tester, find.widgetWithText(DangerButton, 'Delete'));
    expect(_inSidebar('budget-check'), findsOneWidget);
    expect(kit.api.folders, isEmpty);
  });

  testWidgets('a closed folder says that an entry in it differs', (
    tester,
  ) async {
    late final String folder;
    late final String calendar;
    await kit.show(
      tester,
      seams: CapabilitySeams(
        rowMark: (id) => id == calendar ? 'Differs' : null,
      ),
      arrange: (api) async {
        calendar = api.idOf('calendar.json');
        folder = await api.capabilitiesNewFolder(
          kind: BridgeFolderKind.mcpServer,
          name: 'Office',
        );
        await api.capabilitiesMoveToFolder(
          item: calendar,
          kind: BridgeFolderKind.mcpServer,
          folder: folder,
        );
      },
    );
    double markTop() => tester.getCenter(_inSidebar('Differs')).dy;
    double rowTop(String row) => tester.getCenter(_inSidebar(row)).dy;
    expect(markTop(), rowTop('calendar'));
    await _tap(tester, _inSidebar('Office'));
    expect(markTop(), rowTop('Office'));
    expect(
      find.bySemanticsLabel('Office, folder, collapsed, differs'),
      findsOneWidget,
    );
  });

  testWidgets('Liquid’s own entries offer no edits', (tester) async {
    await kit.show(tester, arrange: catalog);
    for (final own in ['liquid-defaults', 'liquid-apps', 'liq']) {
      await _menu(tester, own);
      expect(find.text('Rename…'), findsNothing, reason: own);
      expect(find.text('Edit…'), findsNothing, reason: own);
      expect(find.text('Move to folder'), findsNothing, reason: own);
    }
    await _tap(tester, _inSidebar('liq'));
    expect(_meta(tester), 'CLI · Taught by Liquid’s skills');
    expect(
      find.descendant(
        of: find.byKey(const Key('capability header')),
        matching: find.byTooltip('More actions'),
      ),
      findsNothing,
    );
    expect(find.text('Edit…'), findsNothing);
  });

  testWidgets('a CLI is added and edited by hand and promises nothing about '
      'access', (tester) async {
    await kit.show(tester, arrange: catalog);
    await _tap(tester, find.byTooltip('Add CLI or script…'));
    await tester.enterText(_field('Name'), 'stripe');
    await tester.enterText(_field('Command'), 'stripe');
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(PrimaryButton, 'Add'));
    expect(kit.api.calls.last, 'new CLI stripe: stripe');
    expect(_meta(tester), 'CLI · no skill names it');
    expect(
      find.text(
        'Sets don’t hold CLIs: an agent can run any CLI its account can '
        'reach.',
      ),
      findsOneWidget,
    );

    expect(
      tester.getTopLeft(find.text('Edit…')).dx,
      moreOrLessEquals(
        tester.getTopLeft(find.textContaining('Sets don’t hold CLIs')).dx,
        epsilon: 1,
      ),
    );
    await _tap(tester, find.text('Edit…'));
    await tester.enterText(_field('Command'), '/opt/bin/stripe');
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(PrimaryButton, 'Save'));
    expect(kit.api.calls.last, 'edit CLI stripe: /opt/bin/stripe');
    expect(find.text('/opt/bin/stripe'), findsOneWidget);

    await _menu(tester, 'gh');
    await _tap(tester, find.text('Delete CLI…'));
    expect(
      find.text(
        'It leaves this list, not the agent hosts. release-notes still '
        'names it.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('Make a skill with Tide starts the skill and asks Tide to '
      'write it', (tester) async {
    final asked = <String>[];
    await kit.show(tester, arrange: catalog);
    kit.workspace.askTide = (request) async => asked.add(request);
    await _menu(tester, 'gh');
    expect(
      find.text('Make a skill with Tide', findRichText: true),
      findsNothing,
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    await _menu(tester, 'sync_invoices.sh');
    expect(find.text('Copy name'), findsOneWidget);
    await _tap(tester, find.text('Make a skill with Tide', findRichText: true));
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
    final bar = find.byKey(const Key('command center'));
    Finder inBar(String text) =>
        find.descendant(of: bar, matching: find.text(text));
    Future<void> type(String text) async {
      await tester.enterText(
        find.descendant(of: bar, matching: find.byType(TextField)),
        text,
      );
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();
    }

    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    for (final word in ['command', 'Prompt']) {
      await type(word);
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
      expect(inBar('Flags a milestone over budget.'), findsOneWidget);
    }
    await _tap(tester, inBar('/release-notes'));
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
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    final bar = find.byKey(const Key('command center'));
    await tester.enterText(
      find.descendant(of: bar, matching: find.byType(TextField)),
      'prompt',
    );
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    final detail = tester.getRect(find.text(said));
    expect(detail.width, greaterThan(tester.getSize(bar).width * 0.7));
  });

  testWidgets('a CLI says who edited it last', (tester) async {
    await kit.show(
      tester,
      arrange: (api) async {
        await catalog(api);
        api.edited[api.clis.keys.first] = byMara();
      },
    );
    await _tap(tester, _inSidebar(kit.api.clis.values.first.name));
    expect(
      tester
          .widget<Text>(find.byKey(const Key('capability meta')))
          .textSpan!
          .toPlainText(),
      endsWith(' · edited 11:20 by Mara'),
    );
  });

  testWidgets('a folder of MCP servers groups them on a set’s page too', (
    tester,
  ) async {
    await kit.show(
      tester,
      arrange: (api) async {
        await catalog(api);
        final folder = await api.capabilitiesNewFolder(
          kind: BridgeFolderKind.mcpServer,
          name: 'Office',
        );
        await api.capabilitiesMoveToFolder(
          item: api.idOf('calendar.json'),
          kind: BridgeFolderKind.mcpServer,
          folder: folder,
        );
      },
    );
    await _tap(tester, _inSidebar('Hiring'));
    final folder = find.text('Office').last;
    final calendar = find.bySemanticsLabel('calendar in Hiring');
    expect(folder, findsOneWidget);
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
