import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/sidebar_row.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';

import 'capabilities_kit.dart';
import 'core_workspace.dart';
import 'focus_kit.dart';
import 'steps_kit.dart';

Future<void> _menu(WidgetTester tester, String row) =>
    tap(tester, inSidebar(row), buttons: kSecondaryButton);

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
    expect((finance.name, finance.kind), ('Finance', FolderKind.skill));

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

    final more = find.descendant(
      of: find.ancestor(
        of: inSidebar('Finance'),
        matching: find.byType(CapabilitySideRow),
      ),
      matching: find.byType(MenuButton<VoidCallback>),
    );
    await tabTo(tester, more);
    await key(tester, .enter);
    expectOne(find.text('Delete folder…'));
    await key(tester, .escape);

    await _menu(tester, 'Finance');
    await tap(tester, find.text('Delete folder…'));
    expectOne(find.text('Its entries stay, outside the folder.'));
    await tap(tester, find.widgetWithText(DangerButton, 'Delete'));
    expectOne(inSidebar('budget-check'));
    expect(kit.core.tree.folders, isEmpty);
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

    final asked = <String>[];
    kit.workspace.askTide = (request) async => asked.add(request);
    await _menu(tester, 'sync_invoices.sh');
    await tap(tester, find.text('Make a skill with Tide', findRichText: true));
    expect(asked.single, contains('`~/bin/sync_invoices.sh`'));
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
    expectText(
      'Sets don’t hold CLIs: an agent can run any CLI its account can '
      'reach.',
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
    expectText(
      'It leaves this list, not the agent hosts. release-notes still '
      'names it.',
    );
  });
}
