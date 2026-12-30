import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/browser/browser_defaults.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/settings/client_pages.dart';
import 'package:liquid/src/settings_file.dart';

import 'focus_kit.dart';

void main() {
  test('saving display choices drops unsupported permission settings', () {
    final settings = ChatSettings.fromJson({
      'newThreadPermissions': 'supervised',
      'resizeImages': true,
    });
    final saved = settings.copyWith(resizeImages: false).toJson();
    expect(saved['resizeImages'], isFalse);
    expect(saved, isNot(contains('newThreadPermissions')));
    expect(
      const ChatSettings().toJson(),
      isNot(contains('newThreadPermissions')),
    );
  });

  test('new-thread defaults survive a chat.json round trip', () {
    final restored = ChatSettings.fromJson(
      const ChatSettings(
        newThreadModel: BridgeModelChoice(
          instance: 'claudeAgent',
          model: 'claude-sonnet-5-5',
          optionIds: ['effort', 'fastMode'],
          values: ['high', 'true'],
          toggleIds: ['fastMode'],
        ),
      ).toJson(),
    );
    final model = restored.newThreadModel!;
    expect(model.model, 'claude-sonnet-5-5');
    expect(model.optionIds, ['effort', 'fastMode']);
    expect(model.values, ['high', 'true']);
    expect(model.toggleIds, ['fastMode']);
  });

  test('the profiles of the former own Browser leave chat.json at the first '
      'start', () async {
    final dir = await Directory.systemTemp.createTemp('liquid-chat');
    addTearDown(() => dir.delete(recursive: true));
    final file = File('${dir.path}/chat.json');
    await file.writeAsString(
      '{"followUp": "queue", "browser": {"zoom": 1.5, "profiles": '
      '{"plain": {"default": ["nas.example"]}}}}',
    );
    final settings = await ChatSettingsController.load(SettingsFile(file));
    expect(settings.value.followUp, FollowUp.queue);
    expect(settings.value.browser.zoom, 1.5);
    final kept = await SettingsFile(file).load();
    expect(kept.toString(), isNot(contains('nas.example')));
    expect(ChatSettings.fromJson(kept!).browser.zoom, 1.5);
  });

  test('the opening place, image resizing and confirmations survive a '
      'chat.json round trip and start as T3 Code has them', () {
    const defaults = ChatSettings();
    expect(defaults.openAtLastMessage, isFalse);
    expect(defaults.sideThreads, SideThreadPlace.panel);
    expect(defaults.resizeImages, isTrue);
    expect(defaults.confirmArchive, isFalse);
    expect(defaults.confirmDelete, isTrue);
    expect(defaults.confirmTerminalClose, isTrue);
    final changed = ChatSettings.fromJson(
      defaults
          .copyWith(
            openAtLastMessage: true,
            sideThreads: .main,
            resizeImages: false,
            confirmArchive: true,
            confirmDelete: false,
            confirmTerminalClose: false,
          )
          .toJson(),
    );
    expect(changed.openAtLastMessage, isTrue);
    expect(changed.sideThreads, SideThreadPlace.main);
    expect(changed.resizeImages, isFalse);
    expect(changed.confirmArchive, isTrue);
    expect(changed.confirmDelete, isFalse);
    expect(changed.confirmTerminalClose, isFalse);
  });

  test(
    'a saved model whose option ids and values differ in count is dropped',
    () {
      final restored = ChatSettings.fromJson({
        'newThreadModel': {
          'instance': 'claudeAgent',
          'model': 'claude-sonnet-5-5',
          'optionIds': ['effort'],
          'values': <String>[],
        },
      });
      expect(restored.newThreadModel, isNull);
    },
  );

  test(
    'a saved model with a malformed option is dropped, not half-restored',
    () {
      final restored = ChatSettings.fromJson({
        'newThreadModel': {
          'instance': 'claudeAgent',
          'model': 'claude-sonnet-5-5',
          'optionIds': ['effort'],
          'values': [1],
        },
      });
      expect(restored.newThreadModel, isNull);
    },
  );

  testWidgets('Hide successful says it keeps failures and stopped calls', (
    tester,
  ) async {
    await pumpApp(
      tester,
      Scaffold(
        body: ChatPane(settings: ChatSettingsController(const ChatSettings())),
      ),
      size: const Size(1600, 1000),
    );
    expectOne(
      find.textContaining('Hide successful keeps failures and stopped calls.'),
    );
  });

  testWidgets('the Browser section sets size, zoom, appearance and search '
      'engine', (tester) async {
    final settings = ChatSettingsController(const ChatSettings());
    await pumpApp(
      tester,
      Scaffold(body: ChatPane(settings: settings)),
      size: const Size(1000, 2400),
    );
    BrowserDefaults browser() => settings.value.browser;
    Future<void> pick(String title, String choice) async {
      await tap(tester, find.byKey(Key(title)));
      await tap(tester, find.text(choice).last);
    }

    await pick('Default browser viewport', 'Responsive');
    expect(
      (browser().viewport!.width, browser().viewport!.height),
      (1280, 800),
    );
    final width = find.descendant(
      of: find.byKey(const Key('default viewport width')),
      matching: find.byType(TextField),
    );
    await tester.enterText(width, '100');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expectOne(find.text('Enter a number from 240 to 3840'));
    expect(browser().viewport!.width, 1280);
    await pick('Default browser viewport', 'iPad Mini');
    await tap(tester, find.byTooltip('Rotate to landscape'));
    expect(
      (browser().viewport!.width, browser().viewport!.height),
      (1024, 768),
    );
    await tap(
      tester,
      find.byTooltip('Reset default browser viewport to default'),
    );
    expect(browser().viewport, isNull);

    await pick('Default browser zoom', '125%');
    expect(browser().zoom, 1.25);

    await pick('Default browser appearance', 'Dark');
    expect(browser().appearance, BrowserAppearance.dark);

    await pick('Search engine', 'Custom');
    final custom = find.descendant(
      of: find.byKey(const Key('custom search URL')),
      matching: find.byType(TextField),
    );
    await tester.enterText(custom, 'https://find.example/');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Searches use DuckDuckGo until then.'));
    await tester.enterText(custom, 'https://find.example/%s');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(browser().searchTemplate, 'https://find.example/%s');
  });
}
