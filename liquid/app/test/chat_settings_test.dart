import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/settings/client_pages.dart';

import 'focus_kit.dart';

void main() {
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
        newThreadPermissions: BridgePermissions.auto,
      ).toJson(),
    );
    final model = restored.newThreadModel!;
    expect(model.model, 'claude-sonnet-5-5');
    expect(model.optionIds, ['effort', 'fastMode']);
    expect(model.values, ['high', 'true']);
    expect(model.toggleIds, ['fastMode']);
    expect(restored.newThreadPermissions, BridgePermissions.auto);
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
}
