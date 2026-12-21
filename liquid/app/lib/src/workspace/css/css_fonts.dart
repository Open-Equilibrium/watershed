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

  static const _generic = {
    'system-ui': '.AppleSystemUIFont',
    'sans-serif': 'Helvetica',
    'serif': 'Times',
    'monospace': 'Courier',
    'cursive': 'Apple Chancery',
    'fantasy': 'Papyrus',
  };

  static const last = 'Times';

  static const raised = {'Times', 'Helvetica', 'Courier'};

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

  FontPick pick(List<Object?> faces, int code) {
    final families = <String>[];
    CssFace? first;
    FaceWish? wish;
    for (final entry in faces) {
      if (entry is String) families.add(_named(entry));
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
