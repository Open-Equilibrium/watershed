import 'dart:math' as math;

import 'package:flutter/foundation.dart';

import 'browser_address.dart';
import 'browser_viewport.dart';

const browserZoomLevels = <double>[
  0.25,
  0.33,
  0.5,
  0.67,
  0.75,
  0.8,
  0.9,
  1.0,
  1.1,
  1.25,
  1.5,
  1.75,
  2.0,
  2.5,
  3.0,
  4.0,
  5.0,
];

double zoomStep(double zoom, int by) {
  if (by == 0) return 1.0;
  final index = browserZoomLevels.lastIndexWhere(
    (level) => level <= zoom + 0.001,
  );
  return browserZoomLevels[math.max(
    0,
    math.min(index + by, browserZoomLevels.length - 1),
  )];
}

enum BrowserAppearance(final String label) {
  system('System'),
  light('Light'),
  dark('Dark'),
}

enum SearchEngine(final String label, final String template) {
  duckduckgo('DuckDuckGo', duckDuckGoSearch),
  google('Google', 'https://www.google.com/search?q=%s'),
  bing('Bing', 'https://www.bing.com/search?q=%s'),
  brave('Brave Search', 'https://search.brave.com/search?q=%s'),
  kagi('Kagi', 'https://kagi.com/search?q=%s'),
  ecosia('Ecosia', 'https://www.ecosia.org/search?q=%s'),
  custom('Custom', ''),
}

@immutable
class const BrowserDefaults({
  final DeviceViewport? viewport,
  final double zoom = 1,
  final BrowserAppearance appearance = .system,
  final SearchEngine search = .duckduckgo,
  final String customSearch = '',
}) {
  factory BrowserDefaults.fromJson(Object? json) {
    if (json is! Map<String, Object?>) return const BrowserDefaults();
    return BrowserDefaults(
      viewport: viewportFromJson(json['viewport']),
      zoom: switch (json['zoom']) {
        final num zoom when browserZoomLevels.contains(zoom) => zoom.toDouble(),
        _ => 1,
      },
      appearance: .values.asNameMap()[json['appearance']] ?? .system,
      search: .values.asNameMap()[json['search']] ?? .duckduckgo,
      customSearch: switch (json['customSearch']) {
        final String template => template,
        _ => '',
      },
    );
  }

  String get searchTemplate => search != .custom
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
  }) => BrowserDefaults(
    viewport: viewport == null ? this.viewport : viewport(),
    zoom: zoom ?? this.zoom,
    appearance: appearance ?? this.appearance,
    search: search ?? this.search,
    customSearch: customSearch ?? this.customSearch,
  );

  Map<String, Object?> toJson() => {
    if (viewport case final size?) 'viewport': viewportToJson(size),
    'zoom': zoom,
    'appearance': appearance.name,
    'search': search.name,
    'customSearch': customSearch,
  };
}
