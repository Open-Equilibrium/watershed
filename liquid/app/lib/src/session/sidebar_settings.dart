import 'package:flutter/foundation.dart';

import '../settings_file.dart';

const _searchLimit = 10;

@immutable
class SidebarSettings {
  const SidebarSettings({this.searches = const []});

  factory SidebarSettings.fromJson(Map<String, Object?> json) =>
      SidebarSettings(searches: _texts(json['searches']));

  final List<String> searches;

  Map<String, Object?> toJson() => {'searches': searches};

  SidebarSettings copyWith({List<String>? searches}) =>
      SidebarSettings(searches: searches ?? this.searches);
}

List<String> _texts(Object? json) => [
  if (json is List)
    for (final text in json)
      if (text is String) text,
];

class SidebarSettingsController extends SavedSettings<SidebarSettings> {
  SidebarSettingsController([
    SidebarSettings value = const SidebarSettings(),
    SettingsFile? file,
  ]) : super(
         value,
         file == null ? null : (sidebar) => file.save(sidebar.toJson()),
         'the sidebar',
       );

  static Future<SidebarSettingsController> load(SettingsFile file) async {
    final json = await file.load();
    return SidebarSettingsController(
      json == null ? const SidebarSettings() : SidebarSettings.fromJson(json),
      file,
    );
  }

  Future<void> rememberSearch(String typed) {
    final search = typed.trim();
    if (search.isEmpty) return Future.value();
    return change(
      value.copyWith(
        searches: [
          search,
          for (final known in value.searches)
            if (known != search) known,
        ].take(_searchLimit).toList(),
      ),
    );
  }

  Future<void> forgetSearches() => change(value.copyWith(searches: const []));
}
