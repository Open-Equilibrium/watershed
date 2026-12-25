import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/entry_switch.dart';
import 'package:liquid/src/rust/api/capability_sets.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';

import 'capabilities_connected_kit.dart';
import 'capabilities_kit.dart';
import 'focus_kit.dart' show expectNone, expectOne;
import 'shared_state.dart';

BridgeServerTool _tool(String name, String description, {bool reads = true}) =>
    BridgeServerTool(name: name, description: description, reads: reads);

final _read = _tool('issue_read', 'Read an issue');
final _list = _tool('list_issues', 'List issues of a repository');
final _write = _tool('issue_write', 'Create or edit an issue', reads: false);
final _delete = _tool('delete_file', 'Delete a file', reads: false);

BridgeServerTools _seen(
  List<BridgeServerTool> tools, {
  bool signsIn = false,
  int at = 1,
}) => BridgeServerTools(
  server: 'github',
  tools: tools,
  signsIn: signsIn,
  seenMs: at,
);

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await settle(tester);
}

Finder _opener(String note) =>
    find.bySemanticsLabel('Tools of github in Hiring, $note');

Finder _switchOf(String tool) => find.bySemanticsLabel('$tool in Hiring');

bool _on(WidgetTester tester, String tool) => tester
    .getSemantics(_switchOf(tool))
    .flagsCollection
    .isToggled
    .toBoolOrNull()!;

void main() {
  final kit = ConnectedKit();

  Future<void> open(
    WidgetTester tester, {
    BridgeServerTools? seen,
    bool online = true,
  }) async {
    await kit.show(
      tester,
      arrange: (kit) {
        kit.links.toolsOn[null] = [?seen];
        if (!online) kit.links.up.clear();
      },
    );
    kit.core
      ..seedSets()
      ..switchOn('github.json', set: 'Hiring');
    await settle(tester);
    await _tap(tester, inSidebar('Hiring'));
  }

  (BridgeToolMode, List<String>)? chosen() {
    final choice = kit.core.setNamed('Hiring').tools.singleOrNull;
    if (choice == null) return null;
    return (
      choice.mode,
      [
        for (final tool in choice.tools)
          if (tool.enabled) tool.name,
      ],
    );
  }

  testWidgets('a server that is on opens to its tools, and one switch under '
      'another mode makes a fixed list of what is on', (tester) async {
    final semantics = tester.ensureSemantics();
    await open(tester, seen: _seen([_read, _write, _list]));
    expect(_opener('all tools'), findsOneWidget);
    expectNone(find.text('issue_read'));
    expectNone(find.bySemanticsLabel(RegExp('^Tools of calendar')));

    await _tap(tester, find.text('all tools'));
    expectOne(find.text('Only read'));
    expectOne(find.text('as the server says'));
    expectOne(find.text('Can change something'));
    expect([
      for (final tool in [_read, _list, _write]) _on(tester, tool.name),
    ], everyElement(isTrue));

    await _tap(tester, find.text('Read only'));
    expect(chosen()?.$1, BridgeToolMode.readOnly);
    expect(chosen()?.$2, []);
    expect(_opener('read only · 2 of 3 tools'), findsOneWidget);
    expect(_on(tester, 'issue_write'), isFalse);

    await _tap(tester, _switchOf('issue_write'));
    expect(chosen()?.$1, BridgeToolMode.selected);
    expect(chosen()?.$2, ['issue_read', 'issue_write', 'list_issues']);
    expect(_opener('3 of 3 tools'), findsOneWidget);
    await _tap(tester, _switchOf('list_issues'));
    expect(_opener('2 of 3 tools'), findsOneWidget);

    await _tap(tester, find.text('All tools'));
    expect(chosen(), isNull);
    expect(_opener('all tools'), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('a server whose tools are unknown is asked once on a host, a '
      'failure says why, and tools that came later stand first and off', (
    tester,
  ) async {
    await open(tester);
    await _tap(tester, find.text('all tools'));
    expectOne(find.text('Liquid doesn’t know this server’s tools yet.'));
    expectNone(find.text('Selected'));
    expectNone(find.text('Find a tool'));
    kit.links.look = (_) => throw StateError('It did not start');
    await _tap(tester, find.text('Look up on This Mac'));
    expectOne(find.textContaining('It did not start'));

    kit.links.look = (_) => _seen([_read, _write]);
    await _tap(tester, find.text('Look up on This Mac'));
    expect(kit.links.looks, [(null, 'github'), (null, 'github')]);
    expectNone(find.textContaining('It did not start'));
    expectOne(find.text('issue_read'));

    await _tap(tester, find.text('Selected'));
    expectOne(find.text('2 of 2 tools'));
    kit.links.look = (_) => _seen([_read, _write, _list, _delete], at: 2);
    await _tap(tester, find.byTooltip('Look up again on This Mac'));
    expectOne(find.text('2 of 4 tools · 2 new'));
    expectOne(find.text('New since you chose'));
    expect(find.text('New'), findsNWidgets(2));
    await _tap(tester, _switchOf('list_issues'));
    expectNone(find.text('New since you chose'));
    expectOne(find.text('3 of 4 tools'));
  });

  testWidgets('a finished look-up shows although an older reading of the host '
      'is still on its way or the next one fails', (tester) async {
    await open(tester);
    await _tap(tester, find.text('all tools'));
    final stall = kit.links.stallTools = Completer<void>();
    await tester.pump(const Duration(minutes: 1));
    kit.links.reach(null, online: false);
    kit.links.reach(null);
    kit.links.look = (_) => _seen([_read]);
    await _tap(tester, find.text('Look up on This Mac'));
    expectOne(find.text('issue_read'));
    stall.complete();
    await settle(tester);
    expectOne(find.text('issue_read'));

    kit.links.toolsError = StateError('The connection broke');
    kit.links.look = (_) => _seen([_read, _write], at: 2);
    await _tap(tester, find.byTooltip('Look up again on This Mac'));
    expectOne(find.text('issue_write'));
  });

  testWidgets('a server switched with the keyboard keeps the focus on its '
      'switch', (tester) async {
    await open(tester, seen: _seen([_read]));
    Focus.of(
      tester.element(
        find
            .descendant(
              of: _switchOf('github'),
              matching: find.byType(SwitchMark),
            )
            .first,
      ),
    ).requestFocus();
    await tester.pump();
    for (final tools in [findsNothing, findsOneWidget, findsNothing]) {
      await tester.sendKeyEvent(.space);
      await settle(tester);
      expect(find.text('all tools'), tools);
    }
  });

  testWidgets('Read only can be chosen before the tools are known', (
    tester,
  ) async {
    await open(tester, online: false);
    await _tap(tester, find.text('all tools'));
    expectOne(find.textContaining('No agent host is connected.'));
    expectNone(find.textContaining('Look up'));
    await _tap(tester, find.text('Read only'));
    expect(chosen()?.$1, BridgeToolMode.readOnly);
    expect(chosen()?.$2, []);
    expectOne(find.text('read only'));
  });

  testWidgets('a server that asks for a sign-in keeps all tools and says why', (
    tester,
  ) async {
    await open(tester, seen: _seen([], signsIn: true));
    await _tap(tester, find.text('all tools'));
    expectOne(
      find.text(
        'github asks for a sign-in, so a set can only give all of its tools.',
      ),
    );
    expectNone(find.text('Read only'));
    expectNone(find.byType(Segments<BridgeToolMode>));
    expectOne(find.text('Look up again on This Mac'));
  });

  testWidgets('a limited server that turns out to ask for a sign-in says it '
      'is missing, and All tools brings it back', (tester) async {
    await open(tester);
    await _tap(tester, find.text('all tools'));
    await _tap(tester, find.text('Read only'));
    kit.links.look = (_) => _seen([], signsIn: true);
    await _tap(tester, find.text('Look up on This Mac'));
    expectOne(
      find.textContaining(
        'Until you choose All tools, threads with Hiring don’t get it.',
      ),
    );
    await _tap(tester, find.text('All tools'));
    expect(chosen(), isNull);
    expectNone(find.textContaining('Until you choose'));
  });

  testWidgets('the tools open and close with the arrow keys and Find narrows '
      'them by name and description', (tester) async {
    await open(tester, seen: _seen([_read, _write, _list, _delete]));
    Focus.of(tester.element(find.text('all tools'))).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(.arrowRight);
    await settle(tester);
    expectOne(find.text('delete_file'));
    await tester.enterText(find.byKey(const Key('find a tool')), 'REPOSITORY');
    await settle(tester);
    expectOne(find.text('list_issues'));
    expectNone(find.text('delete_file'));
    expectNone(find.text('Can change something'));
    await tester.enterText(find.byKey(const Key('find a tool')), 'nothing');
    await settle(tester);
    expectOne(find.text('No tool matches'));

    Focus.of(tester.element(find.text('all tools'))).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(.arrowLeft);
    await settle(tester);
    expectNone(find.text('No tool matches'));
  });

  testWidgets('quick switches end in what the person last saw, and a server '
      'that is off has no tools to open', (tester) async {
    await open(tester, seen: _seen([_read, _write, _list]));
    await _tap(tester, find.text('all tools'));
    await tester.tap(_switchOf('issue_read'));
    await tester.tap(_switchOf('issue_write'));
    await settle(tester);
    expect(chosen()?.$1, BridgeToolMode.selected);
    expect(chosen()?.$2, ['list_issues']);
    expectOne(find.text('1 of 3 tools'));

    await _tap(tester, _switchOf('github'));
    expectNone(find.text('issue_read'));
    expectNone(find.text('1 of 3 tools'));
    await _tap(tester, _switchOf('github'));
    expectOne(find.text('1 of 3 tools'));
  });

  testWidgets('long names and descriptions stay in one line on a narrow page', (
    tester,
  ) async {
    final long = _tool('n' * 128, 'word ' * 40);
    await open(tester, seen: _seen([long]));
    await _tap(tester, find.text('all tools'));
    await sizeWindow(tester, const Size(640, 700));
    await settle(tester);
    expect(tester.takeException(), isNull);
    expect(tester.getSize(find.text('n' * 128)).height, lessThan(30));
  });
}
