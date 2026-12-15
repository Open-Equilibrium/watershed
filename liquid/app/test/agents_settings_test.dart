import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/central_config.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings/central_config.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';

import 'fake_backend.dart';
import 'fake_host.dart';
import 'focus_kit.dart';

class FakeCentralConfig implements CentralConfig {
  final calls = <String>[];
  var _proposals = 0;

  @override
  Future<BridgeCentralConfig> read() async => BridgeCentralConfig(
    instructions: [
      BridgeConfigItem(
        name: 'news-bot',
        text: 'Read the feeds.',
        liquid: false,
      ),
    ],
    skills: [
      BridgeConfigItem(
        name: 'weekly-review',
        text: 'Summarize the week.',
        liquid: false,
      ),
      BridgeConfigItem(
        name: 'liquid-apps',
        text: 'Build Liquid Apps.',
        liquid: true,
      ),
    ],
    mcpServers: [
      BridgeConfigItem(
        name: 'docs',
        text: '{"url": "https://docs.example"}',
        liquid: false,
      ),
    ],
  );

  @override
  Future<int> proposeInstruction(String name, String text) async {
    calls.add('propose instruction $name');
    return ++_proposals;
  }

  @override
  Future<int> proposeSkill(String name, String text) async {
    calls.add('propose skill $name');
    return ++_proposals;
  }

  @override
  Future<void> approve(int number) async {
    calls.add('approve $number');
  }
}

void main() {
  Future<void> openAgents(WidgetTester tester, CentralConfig config) async {
    await tester.binding.setSurfaceSize(const Size(1600, 1000));
    final shortcuts = await ShortcutController.load(
      MemoryStore(ShortcutSettings.standard()),
      FakeHost(),
    );
    final state = SessionState(FakeAgentHost());
    await state.open('thread-1', root: acmeRoot);
    await pumpApp(
      tester,
      AgentShell(state: state, shortcuts: shortcuts, centralConfig: config),
    );
    await tester.sendKeyDownEvent(
      LogicalKeyboardKey.metaLeft,
      platform: 'macos',
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.comma, platform: 'macos');
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft, platform: 'macos');
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('settings agents')));
  }

  testWidgets('Settings › Agents lists the instructions, skills and MCP '
      'servers, and tags Liquid’s own skill', (tester) async {
    await openAgents(tester, FakeCentralConfig());
    expectOne(find.text('news-bot'));
    expectOne(find.text('weekly-review'));
    expectOne(find.text('docs'));
    expectOne(find.text('liquid-apps'));
    expectOne(
      find.descendant(
        of: find.byKey(const ValueKey('skill liquid-apps')),
        matching: find.text('Liquid'),
      ),
    );
  });

  testWidgets('Liquid’s own skill shows its text and no Edit', (tester) async {
    await openAgents(tester, FakeCentralConfig());
    await tap(tester, find.text('liquid-apps'));
    expectOne(find.text('Build Liquid Apps.'));
    expectNone(find.text('Edit'));
  });

  testWidgets('saving an edited instruction proposes it, then approves it at '
      'once', (tester) async {
    final config = FakeCentralConfig();
    await openAgents(tester, config);
    await tap(tester, find.text('news-bot'));
    await tap(tester, find.text('Edit'));
    await tester.enterText(
      find.byKey(const Key('config text')),
      'Read the feeds twice.',
    );
    await tap(tester, find.text('Save'));
    expect(config.calls, ['propose instruction news-bot', 'approve 1']);
  });

  testWidgets('saving an unchanged instruction closes the editor without '
      'proposing', (tester) async {
    final config = FakeCentralConfig();
    await openAgents(tester, config);
    await tap(tester, find.text('news-bot'));
    await tap(tester, find.text('Edit'));
    await tap(tester, find.text('Save'));
    expect(config.calls, isEmpty);
    expectNone(find.byKey(const Key('config text')));
  });
}
