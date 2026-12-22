import 'package:flutter/foundation.dart';

import 'browser_address.dart';
import 'browser_engine.dart';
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
    this.search = SearchEngine.duckduckgo,
    this.customSearch = '',
    this.openLinksInApp = false,
  });

  factory BrowserDefaults.fromJson(Object? json) {
    if (json is! Map<String, Object?>) return const BrowserDefaults();
    return BrowserDefaults(
      viewport: _viewportOf(json['viewport']),
      zoom: switch (json['zoom']) {
        final num zoom when browserZoomLevels.contains(zoom) => zoom.toDouble(),
        _ => 1,
      },
      search:
          SearchEngine.values.asNameMap()[json['search']] ??
          SearchEngine.duckduckgo,
      customSearch: switch (json['customSearch']) {
        final String template => template,
        _ => '',
      },
      openLinksInApp: json['openLinksInApp'] == true,
    );
  }

  final DeviceViewport? viewport;
  final double zoom;
  final SearchEngine search;
  final String customSearch;
  final bool openLinksInApp;

  String get searchTemplate => search != SearchEngine.custom
      ? search.template
      : isSearchTemplate(customSearch)
      ? customSearch
      : duckDuckGoSearch;

  BrowserDefaults copyWith({
    ValueGetter<DeviceViewport?>? viewport,
    double? zoom,
    SearchEngine? search,
    String? customSearch,
    bool? openLinksInApp,
  }) => BrowserDefaults(
    viewport: viewport == null ? this.viewport : viewport(),
    zoom: zoom ?? this.zoom,
    search: search ?? this.search,
    customSearch: customSearch ?? this.customSearch,
    openLinksInApp: openLinksInApp ?? this.openLinksInApp,
  );

  Map<String, Object?> toJson() => {
    if (viewport case final size?)
      'viewport': {
        'width': size.width,
        'height': size.height,
        'preset': ?size.preset?.id,
      },
    'zoom': zoom,
    'search': search.name,
    'customSearch': customSearch,
    'openLinksInApp': openLinksInApp,
  };
}

DeviceViewport? _viewportOf(Object? json) => switch (json) {
  {'width': final int width, 'height': final int height}
      when deviceViewportFits(width, height) =>
    (
      width: width,
      height: height,
      preset: devicePresets
          .where((preset) => preset.id == json['preset'])
          .firstOrNull,
      aspectRatio: null,
    ),
  _ => null,
};
