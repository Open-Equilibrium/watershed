import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/rust/api/session.dart';

import 'fake_backend.dart';

void main() {
  test('new-thread defaults survive a chat.json round trip', () {
    final restored = ChatSettings.fromJson(
      ChatSettings(
        newThreadModel: choiceOf('claude-sonnet-5-5'),
        newThreadPermissions: BridgePermissions.auto,
      ).toJson(),
    );
    expect(restored.newThreadModel?.model, 'claude-sonnet-5-5');
    expect(restored.newThreadPermissions, BridgePermissions.auto);
  });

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
}
