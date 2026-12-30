import 'package:flutter/foundation.dart';

import '../settings_file.dart';
import 'keymap.dart';

String? _xdg(Map<String, String> environment, String name) {
  final value = environment[name];
  return value == null || value.isEmpty ? null : value;
}

String settingsDirectory(
  Map<String, String> environment,
  TargetPlatform platform,
) => switch (platform) {
  .macOS => '${environment['HOME']}/Library/Application Support/Liquid',
  .windows => '${environment['APPDATA']}\\Liquid',
  _ =>
    '${_xdg(environment, 'XDG_CONFIG_HOME') ?? '${environment['HOME']}/.config'}/liquid',
};

String dataDirectory(
  Map<String, String> environment,
  TargetPlatform platform,
) => switch (platform) {
  .macOS || .windows => settingsDirectory(environment, platform),
  _ =>
    '${_xdg(environment, 'XDG_DATA_HOME') ?? '${environment['HOME']}/.local/share'}/liquid',
};

class ShortcutStore(final SettingsFile _file) {
  Future<ShortcutSettings?> load() async {
    final json = await _file.load();
    if (json == null) return null;
    final settings = ShortcutSettings.fromJson(json);
    if (settings == null) {
      await _file.cannotRead('this version does not know what it holds');
    }
    return settings;
  }

  Future<void> save(ShortcutSettings settings) => _file.save(settings.toJson());
}

class ShortcutController([ShortcutSettings? value, ShortcutStore? store])
    extends SavedSettings<ShortcutSettings> {
  this : super(value ?? .standard(), store?.save, 'the shortcuts');

  static Future<ShortcutController> load(ShortcutStore store) async =>
      ShortcutController(await store.load(), store);
}
