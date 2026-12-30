import 'package:flutter/foundation.dart';

import '../settings_file.dart';
import '../text.dart' show noNotificationsOnLinux;
import 'system_notifications.dart';

enum NotificationMode(
  final String label, {
  final bool shown = false,
  final bool heard = false,
}) {
  off('Off'),
  notifications('Notifications only', shown: true),
  sound('Sound only', heard: true),
  notificationsAndSound('Notifications with sound', shown: true, heard: true),
}

@immutable
class const NotificationSettings({
  final NotificationMode mode = .off,
  final bool inApp = false,
}) {
  factory NotificationSettings.fromJson(Map<String, Object?> json) =>
      NotificationSettings(
        mode: .values.asNameMap()[json['mode']] ?? .off,
        inApp: json['inApp'] == true,
      );

  bool get watches => mode != .off || inApp;

  Map<String, Object?> toJson() => {'mode': mode.name, 'inApp': inApp};

  NotificationSettings copyWith({NotificationMode? mode, bool? inApp}) =>
      NotificationSettings(mode: mode ?? this.mode, inApp: inApp ?? this.inApp);
}

class NotificationSettingsController(
  final SystemNotifications system, [
  NotificationSettings value = const NotificationSettings(),
  SettingsFile? file,
]) extends SavedSettings<NotificationSettings> {
  this
    : super(
        value,
        file == null ? null : (settings) => file.save(settings.toJson()),
        'the notification settings',
      );

  static Future<NotificationSettingsController> load(
    SettingsFile file,
    SystemNotifications system,
  ) async {
    final json = await file.load();
    return NotificationSettingsController(
      system,
      json == null ? const NotificationSettings() : .fromJson(json),
      file,
    );
  }

  Future<String?> choose(NotificationMode mode) async {
    if (mode != .off && defaultTargetPlatform == .linux) {
      return noNotificationsOnLinux;
    }
    if (mode.shown) {
      final bool allowed;
      try {
        allowed = await system.askPermission();
      } on Object {
        return 'Notifications are unavailable on this device. '
            'Sound only is still available.';
      }
      if (!allowed) {
        return 'Allow notifications in your system settings, then choose this '
            'option again. Sound only is still available.';
      }
    }
    await change(value.copyWith(mode: mode));
    return null;
  }
}
