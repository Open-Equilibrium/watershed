import 'package:flutter/foundation.dart';

import 'browser_address.dart';
import 'browser_engine.dart';
import 'browser_profiles.dart';
import 'browser_viewport.dart';

enum SearchEngine {
  duckduckgo('DuckDuckGo', duckDuckGoSearch),
  google('Google', 'https://www.google.com/search?q=%s'),
  bing('Bing', 'https://www.bing.com/search?q=%s'),
  brave('Brave Search', 'https://search.brave.com/search?q=%s'),
  kagi('Kagi', 'https://kagi.com/search?q=%s'),
  ecosia('Ecosia', 'https://www.ecosia.org/search?q=%s'),
  custom('Custom', '');

  const SearchEngine(this.label, this.template);

  final String label;
  final String template;
}

@immutable
class BrowserDefaults {
  const BrowserDefaults({
    this.viewport,
    this.zoom = 1,
    this.appearance = BrowserAppearance.system,
    this.search = SearchEngine.duckduckgo,
    this.customSearch = '',
    this.openLinksInApp = false,
    this.profiles = const BrowserProfiles(),
  });

  factory BrowserDefaults.fromJson(Object? json) {
    if (json is! Map<String, Object?>) return const BrowserDefaults();
    return BrowserDefaults(
      viewport: viewportFromJson(json['viewport']),
      zoom: switch (json['zoom']) {
        final num zoom when browserZoomLevels.contains(zoom) => zoom.toDouble(),
        _ => 1,
      },
      appearance:
          BrowserAppearance.values.asNameMap()[json['appearance']] ??
          BrowserAppearance.system,
      search:
          SearchEngine.values.asNameMap()[json['search']] ??
          SearchEngine.duckduckgo,
      customSearch: switch (json['customSearch']) {
        final String template => template,
        _ => '',
      },
      openLinksInApp: json['openLinksInApp'] == true,
      profiles: BrowserProfiles.fromJson(json['profiles']),
    );
  }

  final DeviceViewport? viewport;
  final double zoom;
  final BrowserAppearance appearance;
  final SearchEngine search;
  final String customSearch;
  final bool openLinksInApp;
  final BrowserProfiles profiles;

  String get searchTemplate => search != SearchEngine.custom
      ? search.template
      : isSearchTemplate(customSearch)
      ? customSearch
      : duckDuckGoSearch;

  BrowserDefaults copyWith({
    ValueGetter<DeviceViewport?>? viewport,
    double? zoom,
    BrowserAppearance? appearance,
    SearchEngine? search,
    String? customSearch,
    bool? openLinksInApp,
    BrowserProfiles? profiles,
  }) => BrowserDefaults(
    viewport: viewport == null ? this.viewport : viewport(),
    zoom: zoom ?? this.zoom,
    appearance: appearance ?? this.appearance,
    search: search ?? this.search,
    customSearch: customSearch ?? this.customSearch,
    openLinksInApp: openLinksInApp ?? this.openLinksInApp,
    profiles: profiles ?? this.profiles,
  );

  Map<String, Object?> toJson() => {
    if (viewport case final size?) 'viewport': viewportToJson(size),
    'zoom': zoom,
    'appearance': appearance.name,
    'search': search.name,
    'customSearch': customSearch,
    'openLinksInApp': openLinksInApp,
    'profiles': profiles.toJson(),
  };
}
