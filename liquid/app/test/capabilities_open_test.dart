import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/tabs/tab_strip.dart';
import 'package:liquid/src/capabilities/first_open.dart';
import 'package:liquid/src/capabilities/sidebar.dart';
import 'package:liquid/src/capabilities/sync.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'capabilities_workspace_fake.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

Future<void> _commandCenter(WidgetTester tester, [String typed = '']) async {
  await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyK);
  if (typed.isNotEmpty) await searchCommandCenter(tester, typed);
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
    expect(inCommandCenter(find.text('Open')), findsOneWidget);
    await tester.tap(inCommandCenter(find.text('Capabilities')));
    await tester.pumpAndSettle();
    expect(find.byType(CapabilitiesSidebar), findsOneWidget);
    await _commandCenter(tester, 'gith');
    expect(inCommandCenter(find.text('github')), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(find.byType(CapabilitiesSidebar), findsOneWidget);
    expect(
      find.descendant(
        of: find.byKey(const Key('capability header')),
        matching: find.text('github'),
      ),
      findsOneWidget,
    );

    await _commandCenter(tester, 'budget');
    expect(inCommandCenter(find.text('budget-check')), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await _commandCenter(tester, 'writing');
    expect(inCommandCenter(find.text('Writing style')), findsOneWidget);
  });

  testWidgets('no tab is selected while Capabilities shows, and ⌘W goes back '
      'to the tab', (tester) async {
    await kit.show(tester, open: false);
    int selected() => tester
        .widgetList<Semantics>(
          find.descendant(
            of: find.byType(TabStrip),
            matching: find.byType(Semantics),
          ),
        )
        .where((node) => node.properties.selected ?? false)
        .length;
    expect(selected(), 1);
    await _commandCenter(tester);
    await tester.tap(inCommandCenter(find.text('Capabilities')));
    await tester.pumpAndSettle();
    expect(selected(), 0);
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyW);
    expect(find.byType(CapabilitiesSidebar), findsNothing);
    expect(selected(), 1);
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
        matching: find.text('github'),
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
    expect(find.textContaining('and they differ.'), findsOneWidget);
    expect(find.textContaining('capability set'), findsNothing);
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

  testWidgets('the first-open screen offers to start empty and says what that '
      'means, or why it failed', (tester) async {
    var started = 0;
    final notices = <String>[];
    await pumpApp(
      tester,
      Scaffold(
        body: FirstOpenScreen(
          notice: notices.add,
          page: FirstOpen(
            area: 'Studio North',
            followers: const ['This Mac'],
            hosts: const [],
            startEmpty: () async {
              if (started++ > 0) throw StateError('disk full');
            },
          ),
        ),
      ),
    );
    expect(
      find.text(
        'Or start with nothing here. What your agent hosts have stays on them, '
        'but their threads get no Skills or MCP servers until a capability set '
        'names them.',
      ),
      findsOneWidget,
    );
    final start = find.widgetWithText(SecondaryButton, 'Start empty');
    await tester.tap(start);
    await tester.pump();
    expect(started, 1);
    expect(notices, isEmpty);
    await tester.tap(start);
    await tester.pump();
    expect(notices.single, contains('Could not start empty.'));
    expect(notices.single, contains('disk full'));
  });

  testWidgets('the first-open screen warns at a host whose sets are lost and '
      'names no difference when there is none', (tester) async {
    var taken = 0;
    await pumpApp(
      tester,
      Scaffold(
        body: FirstOpenScreen(
          page: FirstOpen(
            area: 'Studio North',
            followers: const ['This Mac'],
            hosts: [
              FirstOpenHost(
                address: null,
                name: 'This Mac',
                threads: true,
                primary: true,
                counts: (instructions: 1, skills: 0, mcpServers: 0),
                setsWarning: setsOnlyFrom('This Mac', 3),
                takeOver: () async => taken++,
              ),
            ],
          ),
        ),
      ),
    );
    expect(find.text('Start empty'), findsNothing);
    final warning = find.text(
      '3 capability sets of This Mac are taken over only from This Mac. '
      'Otherwise threads and agents that use one lose its tools until you give '
      'them a set again.',
    );
    final color = tester.element(warning).ws.warning;
    expect(tester.widget<Text>(warning).style!.color, color);
    expect(find.textContaining('differ'), findsNothing);
    await tester.tap(find.text('Take over'));
    expect(taken, 1);
  });
}
