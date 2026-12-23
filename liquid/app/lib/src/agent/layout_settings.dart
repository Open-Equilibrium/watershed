import 'package:flutter/foundation.dart';

import '../settings_file.dart';
import 'rail.dart';

@immutable
class const LayoutSettings({
  final RailItem rail = .library,
  final bool sidebar = true,
}) {
  factory LayoutSettings.fromJson(Map<String, Object?> json) => LayoutSettings(
    rail: .values.asNameMap()[json['rail']] ?? .library,
    sidebar: json['sidebar'] != false,
  );

  Map<String, Object?> toJson() => {'rail': rail.name, 'sidebar': sidebar};
}

class LayoutSettingsController([
  LayoutSettings value = const LayoutSettings(),
  SettingsFile? file,
]) extends SavedSettings<LayoutSettings> {
  this
    : super(
        value,
        file == null ? null : (layout) => file.save(layout.toJson()),
        'the layout',
      );

  static Future<LayoutSettingsController> load(SettingsFile file) async {
    final json = await file.load();
    return LayoutSettingsController(
      json == null ? const LayoutSettings() : .fromJson(json),
      file,
    );
  }
}
