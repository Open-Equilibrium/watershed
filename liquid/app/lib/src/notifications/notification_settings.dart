import 'package:flutter/foundation.dart';

import '../settings_file.dart';
import 'system_notifications.dart';

enum NotificationMode {
  off('Off'),
  notifications('Notifications only', shown: true),
  sound('Sound only', heard: true),
  notificationsAndSound('Notifications with sound', shown: true, heard: true);

  const NotificationMode(this.label, {this.shown = false, this.heard = false});

  final String label;
  final bool shown;
  final bool heard;
}

@immutable
class NotificationSettings {
  const NotificationSettings({
    this.mode = NotificationMode.off,
    this.inApp = false,
  });

  factory NotificationSettings.fromJson(Map<String, Object?> json) =>
      NotificationSettings(
        mode:
            NotificationMode.values.asNameMap()[json['mode']] ??
            NotificationMode.off,
        inApp: json['inApp'] == true,
      );

  final NotificationMode mode;
  final bool inApp;

  bool get watches => mode != NotificationMode.off || inApp;

  Map<String, Object?> toJson() => {'mode': mode.name, 'inApp': inApp};

  NotificationSettings copyWith({NotificationMode? mode, bool? inApp}) =>
      NotificationSettings(mode: mode ?? this.mode, inApp: inApp ?? this.inApp);
}

class NotificationSettingsController
    extends SavedSettings<NotificationSettings> {
  NotificationSettingsController(
    this.system, [
    NotificationSettings value = const NotificationSettings(),
    SettingsFile? file,
  ]) : super(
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
      json == null
          ? const NotificationSettings()
          : NotificationSettings.fromJson(json),
      file,
    );
  }

  final SystemNotifications system;

  Future<String?> choose(NotificationMode mode) async {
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
