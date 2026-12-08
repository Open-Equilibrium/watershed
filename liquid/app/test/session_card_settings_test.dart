import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/session_card_settings.dart';
import 'package:liquid/src/settings_file.dart';

void main() {
  late Directory temp;
  late File file;

  Future<SessionCardSettingsController> load() =>
      SessionCardSettingsController.load(SettingsFile(file));

  setUp(() {
    temp = Directory.systemTemp.createTempSync('session-card-settings');
    file = File('${temp.path}/settings/session_card.json');
  });
  tearDown(() => temp.deleteSync(recursive: true));

  test('keeps the rows hidden across a restart', () async {
    final first = await load();
    expect(
      first.value.shows(CardItem.changes),
      isTrue,
      reason: 'all shown by default',
    );
    await first.change(first.value.withItem(CardItem.changes, false));

    final again = await load();
    expect(again.value.shows(CardItem.changes), isFalse);
    expect(again.value.shows(CardItem.branch), isTrue);
  });
}
