import 'dart:ui' as ui;

import 'css_limits.dart';
import 'css_value.dart';

final class CssFace {
  CssFace(this.family, Json made, {this.weight, this.italic = false})
    : ranges = [
        for (final pair in (made['ranges'] as List? ?? const []).take(
          maxRanges,
        ))
          if (pair case [final int low, final int high]) (low, high),
      ],
      adjust = number(made['adjust'], 1).clamp(0, 10),
      ascent = _share(made['ascent']),
      descent = _share(made['descent']),
      gap = _share(made['gap']);

  final String family;
  final int? weight;
  final bool italic;
  final List<(int, int)> ranges;
  final double adjust;
  final double? ascent;
  final double? descent;
  final double? gap;

  static double? _share(Object? value) =>
      value is num ? number(value).clamp(0, 10) : null;

  bool covers(int code) =>
      ranges.isEmpty ||
      ranges.any((range) => range.$1 <= code && code <= range.$2);
}

typedef FaceWish = ({
  double weight,
  double stretch,
  double lean,
  bool bold,
  bool leaning,
});

typedef FontPick = ({List<String> families, CssFace? face, FaceWish? wish});

final class CssFonts {
  const CssFonts([this._own = const {}]);

  final Map<int, CssFace> _own;

  static const system = '.AppleSystemUIFont';
  static const systemUnits = 2048.0;

  static double opticalSize(double size) => size.clamp(17, 96);

  static const _generic = {
    'system-ui': system,
    'sans-serif': 'Helvetica',
    'serif': 'Times',
    'monospace': 'Courier',
    'cursive': 'Apple Chancery',
    'fantasy': 'Papyrus',
  };

  static const last = 'Times';

  static const raised = {'Times', 'Helvetica', 'Courier'};

  static const _tracks = {
    system: (
      2048,
      [
        ...[(6, 82), (9, 38), (10, 24), (11, 12), (12, 0), (13, -12)],
        ...[(14, -22), (15, -32), (16, -40), (17, -52), (20, -46)],
        ...[(22, -24), (24, 6), (28, 28), (32, 26), (36, 21), (50, 14)],
        ...[(64, 7), (80, 0)],
      ],
    ),
    'Apple Chancery': (
      2048,
      [(5, 50), (6, 50), (12, 0), (18, -25), (36, -50), (73, -50)],
    ),
    'Hoefler Text': (
      2000,
      [(2, 100), (10, 0), (12, -20), (24, -30), (196, -100)],
    ),
    'Skia': (2048, [(9, 15), (10, 0), (12, -5), (18, -25), (19, -25)]),
  };

  double track(String family, double size) => switch (_tracks[family]) {
    (final em, final places) => (_at(places, size) - _at(places, 12)) / em,
    _ => 0,
  };

  static double _at(List<(int, int)> places, double size) {
    var (before, value) = places.first;
    for (final (place, next) in places) {
      if (size <= place) {
        if (place == before) return next.toDouble();
        return value + (next - value) * (size - before) / (place - before);
      }
      (before, value) = (place, next);
    }
    return value.toDouble();
  }

  static final _present = <String, bool>{};

  static double _wide(String family, String other) {
    final builder = ui.ParagraphBuilder(ui.ParagraphStyle())
      ..pushStyle(
        ui.TextStyle(
          fontFamily: family,
          fontFamilyFallback: [other],
          fontSize: 100,
        ),
      )
      ..addText('mmmmiiiiilW0');
    final made = builder.build()
      ..layout(const ui.ParagraphConstraints(width: double.infinity));
    final width = made.maxIntrinsicWidth;
    made.dispose();
    return width;
  }

  static bool _exists(String family) {
    if (_present.length > maxShapes) _present.clear();
    return _present[family] ??=
        _generic.containsValue(family) ||
        _wide(family, 'Courier') == _wide(family, last);
  }

  String _named(String family) => family == 'BlinkMacSystemFont'
      ? _generic['system-ui']!
      : _generic[family.toLowerCase()] ?? family;

  bool varies(List<Object?> faces) => faces.any(
    (entry) =>
        entry is List &&
        (entry.firstOrNull as List? ?? const []).any(
          (index) => _own[index]?.ranges.isNotEmpty ?? false,
        ),
  );

  bool isSystem(List<Object?> faces) =>
      pick(faces, 0x20).families.first == system;

  FontPick pick(List<Object?> faces, int code) {
    final families = <String>[];
    CssFace? first;
    FaceWish? wish;
    for (final entry in faces) {
      if (entry is String) {
        final family = _named(entry);
        if (_exists(family)) families.add(family);
      }
      if (entry case [
        final List<Object?> own,
        final num weight,
        final num stretch,
        final num lean,
        final bool bold,
        final bool leaning,
      ]) {
        for (final index in own) {
          final face = _own[index];
          if (face == null || !face.covers(code)) continue;
          if (families.isEmpty) {
            first = face;
            wish = (
              weight: weight.toDouble(),
              stretch: stretch.toDouble(),
              lean: lean.toDouble(),
              bold: bold,
              leaning: leaning,
            );
          }
          families.add(face.family);
        }
      }
    }
    return (families: families..add(last), face: first, wish: wish);
  }
}
