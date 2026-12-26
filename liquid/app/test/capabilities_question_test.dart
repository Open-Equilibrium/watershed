import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/sync_report.dart';
import 'package:liquid/src/controls.dart';

import 'capabilities_connected_kit.dart';
import 'capabilities_host_fake.dart';
import 'capabilities_kit.dart';
import 'focus_kit.dart';

const _gh3 = '{"command":"gh3"}';

void main() {
  final kit = ConnectedKit();

  Finder button(String label) => find.bySemanticsLabel(label);

  Future<void> press(WidgetTester tester, Finder at) async {
    await tester.ensureVisible(at);
    await tester.tap(at);
    await settle(tester);
  }

  Future<void> retry(WidgetTester tester) async {
    await kit.connected.sync.retry();
    await settle(tester);
  }

  testWidgets('one line says what changed on a host until the page with every '
      'difference is answered', (tester) async {
    final semantics = tester.ensureSemantics();
    await kit.show(tester);
    final mac = kit.links.hosts[null]!;
    expect(mac.blocks[server('calendar')], isNotNull);
    mac
      ..deletes = {
        server('deploy'): ['DEPLOY_KEY'],
      }
      ..blocks.addAll({server('github'): _gh3, server('deploy'): '{"url":"x"}'})
      ..blocks.remove(server('calendar'));
    await retry(tester);
    expectOne(
      find.text(
        'This Mac was changed outside Liquid: 3 MCP servers. It keeps its '
        'versions until you decide.',
      ),
    );
    expectNone(inSidebar('deploy'));

    await press(tester, find.text('Review'));
    expectNone(find.text('Review'));
    for (final text in [
      'MCP server · changed',
      'MCP server · only on This Mac',
      'MCP server · deleted there',
    ]) {
      expectOne(find.text(text));
    }
    expectOne(find.textContaining('gh3'));
    expectOne(
      find.text(
        'Replace also deletes the value of DEPLOY_KEY on This Mac. Liquid has '
        'no copy of it.',
      ),
    );
    expect(
      FocusManager.instance.primaryFocus?.context
          ?.findAncestorWidgetOfExactType<PrimaryButton>(),
      isNull,
    );

    await press(tester, button('Import 3 changes from This Mac'));
    expect(jsonDecode(kit.core.codeOf('github.json')), {'command': 'gh3'});
    expect(jsonDecode(kit.core.codeOf('deploy.json')), {'url': 'x'});
    expect(kit.core.called('capabilities_take_over'), hasLength(1));
    expectNone(inSidebar('calendar'));
    expectNone(find.textContaining('changed outside Liquid'));
    expectOne(find.textContaining('Imported 3 changes from “This Mac”.'));
    semantics.dispose();
  });

  testWidgets('Replace gives the host the Workspace’s versions, and says so '
      'when they changed again', (tester) async {
    await kit.show(tester);
    final mac = kit.links.hosts[null]!;
    mac.blocks[server('github')] = _gh3;
    await retry(tester);
    await press(tester, find.text('Review'));

    mac.blocks[server('github')] = '{"command":"gh4"}';
    await press(tester, find.text('Replace on This Mac'));
    expectOne(find.text(changedAgain('This Mac')));
    expectOne(find.textContaining('gh4'));
    expect(mac.blocks[server('github')], '{"command":"gh4"}');

    mac.deletes = {
      server('github'): ['GITHUB_TOKEN'],
    };
    await press(tester, find.text('Replace on This Mac'));
    expectOne(find.text(changedAgain('This Mac')));
    expectOne(find.textContaining('the value of GITHUB_TOKEN on This Mac'));
    expect(mac.blocks[server('github')], '{"command":"gh4"}');

    await press(tester, find.text('Replace on This Mac'));
    expect(mac.blocks[server('github')], githubJson);
    expectNone(find.textContaining('were changed outside Liquid'));
  });

  testWidgets('while a host answers, the buttons of every host say so', (
    tester,
  ) async {
    await kit.show(tester, buildBlocks: {});
    kit.links.hosts[null]!.blocks[server('github')] = _gh3;
    kit.links.hosts[build]!.blocks[server('github')] = '{"command":"gh4"}';
    await retry(tester);
    await press(tester, find.text('Review'));
    final stall = kit.links.stall = Completer();
    await press(tester, find.text('Replace on This Mac'));
    expect(tester.takeException(), isNull);
    expect(
      find.byTooltip('Wait until This Mac has answered.'),
      findsNWidgets(4),
    );

    stall.complete();
    await settle(tester);
    expect(kit.links.hosts[null]!.blocks[server('github')], githubJson);
    expectNone(find.byTooltip('Wait until This Mac has answered.'));
  });

  testWidgets('the question and a failure are answered with the keyboard '
      'alone', (tester) async {
    await kit.show(tester);
    final mac = kit.links.hosts[null]!;
    mac.blocks[server('github')] = _gh3;
    await retry(tester);
    Finder secondary(String label) =>
        find.widgetWithText(SecondaryButton, label);
    await tabTo(tester, secondary('Review'));
    await key(tester, .enter);
    await tabTo(tester, find.byType(PrimaryButton));
    await tabTo(tester, secondary('Replace on This Mac'));
    await key(tester, .enter);
    await settle(tester);
    expect(mac.blocks[server('github')], githubJson);

    mac.writeError = 'permission denied';
    kit.core.setCode('github.json', _gh3);
    await settle(tester);
    mac.writeError = null;
    await tabTo(tester, secondary('Retry'));
    await tabTo(tester, secondary('Agent hosts'));
    await chord(tester, .shiftLeft, .tab);
    await key(tester, .enter);
    await settle(tester);
    expect(mac.blocks[server('github')], _gh3);
  });

  testWidgets('a host that goes offline takes its buttons with it', (
    tester,
  ) async {
    await kit.show(tester);
    kit.links.hosts[null]!.blocks[server('github')] = _gh3;
    await retry(tester);
    await press(tester, find.text('Review'));
    kit.links.reach(null, online: false);
    await settle(tester);

    expectOne(find.text(wentOffline('This Mac')));
    expectNone(find.text('Import 1 change'));
    expectNone(find.text('Replace on This Mac'));
  });

  testWidgets('every changed host has its section, which names the others '
      'that changed the same item', (tester) async {
    await kit.show(tester, buildBlocks: {});
    kit.links.hosts[null]!.blocks[server('github')] = _gh3;
    kit.links.hosts[build]!.blocks[server('github')] = '{"command":"gh4"}';
    await retry(tester);
    expectOne(
      find.text(
        'This Mac and Build server were changed outside Liquid. They keep '
        'their versions until you decide.',
      ),
    );
    await press(tester, find.text('Review'));
    expectOne(find.text('MCP server · also changed on Build server'));
    expectOne(find.text('MCP server · also changed on This Mac'));
  });

  testWidgets('a host that cannot write says when and why above the page, and '
      'Retry clears it', (tester) async {
    await kit.show(tester);
    final mac = kit.links.hosts[null]!..writeError = 'permission denied';
    kit.core.setCode('github.json', _gh3);
    await settle(tester);
    expectOne(find.textContaining('could not take the changes of'));
    expectOne(find.textContaining('permission denied'));

    mac.writeError = null;
    await press(tester, find.text('Retry'));
    expectNone(find.textContaining('could not take the changes of'));
    expect(mac.blocks[server('github')], _gh3);
  });

  test('the files of a skill are named once each, with what is new and what '
      'is gone', () {
    final at = skill('review');
    expect(
      changedFiles(
        at,
        {'SKILL.md': 'Read.', 'old.md': 'x', 'same.md': 's'},
        {'SKILL.md': 'Run.', 'new.md': 'y', 'same.md': 's'},
      ),
      [
        (name: 'SKILL.md', ours: 'Read.', theirs: 'Run.'),
        (name: 'old.md', ours: 'x', theirs: ''),
        (name: 'new.md', ours: '', theirs: 'y'),
      ],
    );
  });
}
