import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/first_open.dart';
import 'package:liquid/src/capabilities/sidebar.dart';
import 'package:liquid/src/capabilities/sync.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'capabilities_workspace_fake.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

Finder _bar() => find.byKey(const Key('command center'));

Future<void> _commandCenter(WidgetTester tester, [String typed = '']) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
  await tester.pumpAndSettle();
  if (typed.isEmpty) return;
  await tester.enterText(
    find.descendant(of: _bar(), matching: find.byType(TextField)),
    typed,
  );
  await tester.pump(const Duration(milliseconds: 300));
  await tester.pumpAndSettle();
}

void main() {
  final kit = CapsKit();

  Future<String> inThread(
    WidgetTester tester,
    List<BridgeTranscriptItem> Function(String github) transcript,
  ) async {
    final host = FakeAgentHost()..threadList = [threadOf('thread-1')];
    final session = SessionState(host);
    await session.loadStart();
    await kit.show(tester, open: false, session: session);
    final github = kit.api.idOf('github.json');
    host.session.current = snapshotOf(transcript: transcript(github));
    await session.openThread('thread-1', root: acmeRoot);
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    return github;
  }

  testWidgets('the Command Center lists Capabilities under Open and finds '
      'each instruction, skill and MCP server by name', (tester) async {
    await kit.show(tester, open: false);
    await _commandCenter(tester);
    expect(
      find.descendant(of: _bar(), matching: find.text('Open')),
      findsOneWidget,
    );
    await tester.tap(
      find.descendant(of: _bar(), matching: find.text('Capabilities')),
    );
    await tester.pumpAndSettle();
    expect(find.byType(CapabilitiesSidebar), findsOneWidget);
    await _commandCenter(tester, 'github');
    expect(
      find.descendant(of: _bar(), matching: find.text('github.json')),
      findsOneWidget,
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(find.byType(CapabilitiesSidebar), findsOneWidget);
    expect(
      find.descendant(
        of: find.byKey(const Key('capability header')),
        matching: find.text('github.json'),
      ),
      findsOneWidget,
    );

    await _commandCenter(tester, 'budget');
    expect(
      find.descendant(of: _bar(), matching: find.text('budget-check')),
      findsOneWidget,
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await _commandCenter(tester, 'writing');
    expect(
      find.descendant(of: _bar(), matching: find.text('Writing style')),
      findsOneWidget,
    );
  });

  testWidgets('a code link in a sent message shows as the file and opens it '
      'in Capabilities', (tester) async {
    final github = await inThread(
      tester,
      (github) => [
        userMessage(
          1,
          "[github.json](liquid://code/$github) line 1: expected '}'",
        ),
      ],
    );

    final message = find.text(
      "github.json line 1: expected '}'",
      findRichText: true,
    );
    expect(message, findsOneWidget);
    expect(find.textContaining('liquid://', findRichText: true), findsNothing);
    await tester.tapAt(tester.getTopLeft(message) + const Offset(4, 8));
    await tester.pumpAndSettle();

    expect(find.byType(CapabilitiesSidebar), findsOneWidget);
    expect(kit.caps.selected.value, github);
    expect(
      find.descendant(
        of: find.byKey(const Key('capability header')),
        matching: find.text('github.json'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('a code link in a reply opens the file in Capabilities', (
    tester,
  ) async {
    final read = ChatMarkdown.read;
    addTearDown(() => ChatMarkdown.read = read);
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
    final github = await inThread(
      tester,
      (github) => [
        userMessage(1, 'Fix it'),
        reply(1, '[github.json](liquid://code/$github)'),
      ],
    );

    final link = find.text('github.json', findRichText: true);
    expect(link, findsOneWidget);
    await tester.tapAt(tester.getTopLeft(link) + const Offset(4, 8));
    await tester.pumpAndSettle();

    expect(find.byType(CapabilitiesSidebar), findsOneWidget);
    expect(kit.caps.selected.value, github);
  });

  testWidgets('the first-open screen lists each host with its Take over', (
    tester,
  ) async {
    final taken = <String>[];
    await pumpApp(
      tester,
      Scaffold(
        body: FirstOpenScreen(
          machineOf: (address) => address == null ? 'laptop' : 'server',
          page: FirstOpen(
            area: 'Studio North',
            followers: const ['This Mac', 'Build server', 'Laptop'],
            hosts: [
              FirstOpenHost(
                address: null,
                name: 'This Mac',
                threads: true,
                primary: true,
                counts: (instructions: 3, skills: 2, mcpServers: 2),
                takeOver: () async => taken.add('This Mac'),
              ),
              FirstOpenHost(
                address: 'ws://build:3774',
                name: 'Build server',
                threads: false,
                primary: false,
                counts: (instructions: 3, skills: 2, mcpServers: 3),
                differs: 2,
                differsFrom: 'This Mac',
                takeOver: () async => taken.add('Build server'),
              ),
              FirstOpenHost(
                address: 'ws://laptop:3774',
                name: 'Laptop',
                threads: false,
                primary: false,
                offlineSince: DateTime(2026, 12, 19, 9, 10),
              ),
            ],
          ),
        ),
      ),
    );
    expect(find.text('Capabilities'), findsWidgets);
    expect(
      find.text('Studio North · followed by This Mac, Build server and Laptop'),
      findsOneWidget,
    );
    expect(
      find.text('Used for threads · 3 instructions · 2 skills · 2 MCP servers'),
      findsOneWidget,
    );
    expect(
      find.text(
        '3 instructions · 2 skills · 3 MCP servers · differs from This Mac '
        'in 2',
        findRichText: true,
      ),
      findsOneWidget,
    );
    expect(
      find.text('Offline since 09:10 · compared when it is back'),
      findsOneWidget,
    );
    expect(find.text('Take over'), findsNWidgets(2));
    expect(find.bySemanticsLabel('Take over from This Mac'), findsOneWidget);
    expect(
      find.bySemanticsLabel('Take over from Build server'),
      findsOneWidget,
    );
    expect(
      find.text('Liquid’s own skills are already here and are not counted.'),
      findsOneWidget,
    );
    await tester.tap(find.text('Take over').last);
    expect(taken, ['Build server']);
  });
}
