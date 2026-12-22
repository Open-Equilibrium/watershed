import 'package:flutter/foundation.dart';

import '../settings_file.dart';

typedef ProjectPlace = ({String? address, String root});

typedef PressureHide = ({
  String environment,
  String kind,
  int? since,
  int? until,
});

@immutable
class SidebarSettings {
  const SidebarSettings({
    this.projects = const [],
    this.hiddenHosts = const [],
    this.hiddenPressure = const [],
  });

  factory SidebarSettings.fromJson(Map<String, Object?> json) =>
      SidebarSettings(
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
        hiddenPressure: [
          if (json['hiddenPressure'] case final List<Object?> hidden)
            for (final hide in hidden)
              if (hide case {
                'environment': final String environment,
                'kind': final String kind,
              })
                (
                  environment: environment,
                  kind: kind,
                  since: _time(hide['since']),
                  until: _time(hide['until']),
                ),
        ],
      );

  final List<ProjectPlace> projects;
  final List<String?> hiddenHosts;
  final List<PressureHide> hiddenPressure;

  bool shows(ProjectPlace place) =>
      !hiddenHosts.contains(place.address) &&
      (projects.isEmpty || projects.contains(place));

  Map<String, Object?> toJson() => {
    'projects': [
      for (final (:address, :root) in projects)
        {'address': ?address, 'root': root},
    ],
    'hiddenHosts': [for (final address in hiddenHosts) address ?? ''],
    'hiddenPressure': [
      for (final (:environment, :kind, :since, :until) in hiddenPressure)
        {
          'environment': environment,
          'kind': kind,
          'since': ?since,
          'until': ?until,
        },
    ],
  };

  SidebarSettings copyWith({
    List<ProjectPlace>? projects,
    List<String?>? hiddenHosts,
    List<PressureHide>? hiddenPressure,
  }) => SidebarSettings(
    projects: projects ?? this.projects,
    hiddenHosts: hiddenHosts ?? this.hiddenHosts,
    hiddenPressure: hiddenPressure ?? this.hiddenPressure,
  );
}

int? _time(Object? json) => json is int ? json : null;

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

  Future<void> showProjects(List<ProjectPlace> projects) =>
      change(value.copyWith(projects: projects));

  Future<void> toggleProject(ProjectPlace place) =>
      showProjects(_toggled(value.projects, place));

  Future<void> hideHosts(List<String?> addresses) =>
      change(value.copyWith(hiddenHosts: addresses));

  Future<void> hidePressure(List<PressureHide> hidden) =>
      change(value.copyWith(hiddenPressure: hidden));

  Future<void> toggleHost(String? address) =>
      hideHosts(_toggled(value.hiddenHosts, address));

  Future<void> forgetHost(String? address, List<String?> remaining) async {
    final gone = [address, if (remaining.length == 1) remaining.single];
    final hidden = [
      for (final other in value.hiddenHosts)
        if (!gone.contains(other)) other,
    ];
    if (hidden.length < value.hiddenHosts.length) await hideHosts(hidden);
  }

  static List<T> _toggled<T>(List<T> all, T one) => all.contains(one)
      ? [
          for (final other in all)
            if (other != one) other,
        ]
      : [...all, one];
}
