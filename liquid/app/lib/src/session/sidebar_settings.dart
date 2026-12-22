import 'package:flutter/foundation.dart';

import '../settings_file.dart';

const _searchLimit = 10;

typedef ProjectPlace = ({String? address, String root});

@immutable
class SidebarSettings {
  const SidebarSettings({
    this.searches = const [],
    this.projects = const [],
    this.hiddenHosts = const [],
  });

  factory SidebarSettings.fromJson(Map<String, Object?> json) =>
      SidebarSettings(
        searches: _texts(json['searches']),
        projects: [
          if (json['projects'] case final List<Object?> projects)
            for (final project in projects)
              if (project case {'root': final String root})
                (
                  address: switch (project) {
                    {'address': final String address} => address,
                    _ => null,
                  },
                  root: root,
                ),
        ],
        hiddenHosts: [
          for (final address in _texts(json['hiddenHosts']))
            address.isEmpty ? null : address,
        ],
      );

  final List<String> searches;
  final List<ProjectPlace> projects;
  final List<String?> hiddenHosts;

  bool shows(ProjectPlace place) =>
      !hiddenHosts.contains(place.address) &&
      (projects.isEmpty || projects.contains(place));

  Map<String, Object?> toJson() => {
    'searches': searches,
    'projects': [
      for (final (:address, :root) in projects)
        {'address': ?address, 'root': root},
    ],
    'hiddenHosts': [for (final address in hiddenHosts) address ?? ''],
  };

  SidebarSettings copyWith({
    List<String>? searches,
    List<ProjectPlace>? projects,
    List<String?>? hiddenHosts,
  }) => SidebarSettings(
    searches: searches ?? this.searches,
    projects: projects ?? this.projects,
    hiddenHosts: hiddenHosts ?? this.hiddenHosts,
  );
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

  Future<void> showProjects(List<ProjectPlace> projects) =>
      change(value.copyWith(projects: projects));

  Future<void> toggleProject(ProjectPlace place) =>
      showProjects(_toggled(value.projects, place));

  Future<void> hideHosts(List<String?> addresses) =>
      change(value.copyWith(hiddenHosts: addresses));

  Future<void> toggleHost(String? address) =>
      hideHosts(_toggled(value.hiddenHosts, address));

  static List<T> _toggled<T>(List<T> all, T one) => all.contains(one)
      ? [
          for (final other in all)
            if (other != one) other,
        ]
      : [...all, one];

  Future<void> forgetSearches() => change(value.copyWith(searches: const []));
}
