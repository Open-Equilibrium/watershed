import 'dart:async';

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
  String newsBot = 'Read the feeds.';
  Completer<void>? gate;
  Object? readError;

  @override
  Future<BridgeCentralConfig> read() async {
    if (readError case final error?) throw error;
    return BridgeCentralConfig(
      instructions: [
        BridgeConfigItem(name: 'news-bot', text: newsBot, liquid: false),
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
  }

  @override
  Future<bool> proposeInstruction(String name, String text, String base) async {
    calls.add('propose instruction $name over $base');
    await gate?.future;
    if (base != newsBot) return false;
    newsBot = text;
    return true;
  }

  @override
  Future<bool> proposeSkill(String name, String text, String base) async {
    calls.add('propose skill $name');
    return true;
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
    await state.openThread('thread-1', root: acmeRoot);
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

  testWidgets('saving an edited instruction proposes it, which approves it at '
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
    expect(config.calls, ['propose instruction news-bot over Read the feeds.']);
  });

  testWidgets('a save refused because the text changed since it was opened '
      'says so, keeps the edit and shows the new text when reopened', (
    tester,
  ) async {
    final config = FakeCentralConfig();
    await openAgents(tester, config);
    await tap(tester, find.text('news-bot'));
    await tap(tester, find.text('Edit'));
    config.newsBot = 'Read the feeds hourly.';
    await tester.enterText(
      find.byKey(const Key('config text')),
      'Read the feeds twice.',
    );
    await tap(tester, find.text('Save'));
    expect(config.calls, ['propose instruction news-bot over Read the feeds.']);
    expect(config.newsBot, 'Read the feeds hourly.');
    expectOne(
      find.text(
        'This text changed since you opened it. Reopen it to see the new version.',
      ),
    );
    expectOne(find.byKey(const Key('config text')));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await tap(tester, find.text('news-bot'));
    expectOne(find.text('Read the feeds hourly.'));
  });

  testWidgets('while a save is pending the editor is read-only and cannot be '
      'cancelled', (tester) async {
    final config = FakeCentralConfig();
    await openAgents(tester, config);
    await tap(tester, find.text('news-bot'));
    await tap(tester, find.text('Edit'));
    final saving = Completer<void>();
    config.gate = saving;
    await tester.enterText(
      find.byKey(const Key('config text')),
      'Read the feeds twice.',
    );
    await tap(tester, find.text('Save'));
    expect(
      tester.widget<TextField>(find.byKey(const Key('config text'))).readOnly,
      isTrue,
    );

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Cancel'));
    expectOne(find.byKey(const Key('config text')));

    saving.complete();
    await tester.pumpAndSettle();
    expect(config.newsBot, 'Read the feeds twice.');
    expectNone(find.byKey(const Key('config text')));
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

  testWidgets('a refresh that reads again after a failed one clears the '
      'error and keeps the list', (tester) async {
    final config = FakeCentralConfig();
    await openAgents(tester, config);
    config.readError = StateError('the host is busy');
    await tap(tester, find.text('news-bot'));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Could not read this Mac'));
    expectOne(find.text('news-bot'));

    config.readError = null;
    await tap(tester, find.text('news-bot'));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(find.textContaining('Could not read this Mac'));
    expectOne(find.text('news-bot'));
  });
}
