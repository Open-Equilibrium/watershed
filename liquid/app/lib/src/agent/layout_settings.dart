import 'package:flutter/foundation.dart';

import '../settings_file.dart';
import 'rail.dart';

@immutable
class LayoutSettings {
  const LayoutSettings({this.rail = RailItem.library, this.sidebar = true});

  factory LayoutSettings.fromJson(Map<String, Object?> json) => LayoutSettings(
    rail: RailItem.values.asNameMap()[json['rail']] ?? RailItem.library,
    sidebar: json['sidebar'] != false,
  );

  final RailItem rail;
  final bool sidebar;

  Map<String, Object?> toJson() => {'rail': rail.name, 'sidebar': sidebar};
}

class LayoutSettingsController extends SavedSettings<LayoutSettings> {
  LayoutSettingsController([
    LayoutSettings value = const LayoutSettings(),
    SettingsFile? file,
  ]) : super(
         value,
         file == null ? null : (layout) => file.save(layout.toJson()),
         'the layout',
       );

  static Future<LayoutSettingsController> load(SettingsFile file) async {
    final json = await file.load();
    return LayoutSettingsController(
      json == null ? const LayoutSettings() : LayoutSettings.fromJson(json),
      file,
    );
  }
}
