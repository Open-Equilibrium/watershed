import 'css_value.dart';

const maxWork = 200000;
const maxRepeatWork = maxWork ~/ 5;
const maxFillWork = 600;
const workPixels = 1500;
const maxPlanes = 256;
const maxPlaneSteps = 20000;
const maxLiveClips = 64;
const maxSavedStates = 1024;
const maxDrawnPixels = 1048576;
const maxNodes = 3000;
const maxParts = maxNodes * 3;
const maxDepth = 58;
const maxLayers = 16;
const maxStops = 128;
const maxEffects = 64;
const maxTints = 4;
const maxTimers = 100;
const minTimerMs = 50;
const maxTimerMs = 0x7fffffff;
const maxAsks = 64;
const maxTablePlaces = 100000;
const maxColumns = 200;
const maxCrossings = 4;
const maxColumnDepth = 4;
const maxChoices = 500;
const maxAskText = 8192;
const maxWatched = 500;
const maxBlur = 800;
const maxDrawCommands = 40000;
const maxDrawBytes = 640 * 1024;
const maxDashes = 100000;
const maxMarks = 20000;
const maxGlows = 400;
const maxSvgPlaces = 1000;
const maxFilterLayers = 512;
const maxFilterSteps = 24;
const maxClipParts = 256;
const maxTransferLevels = 32;
const maxTileSide = 4096;
const maxTilePixels = 16777216.0;
const maxCanvasSide = 16384;
const maxImagePixels = 16777216;
const maxImagesPixels = maxImagePixels * 4;
const maxShapes = 4000;
const maxAppFonts = 16;
const maxFontChecks = 3;
const maxFontTries = 4;
const maxRanges = 1000;
const maxAppFontBytes = 16 * 1024 * 1024;
const maxFiles = 20;
const maxPastedText = 1 << 20;
const maxGlideSteps = 32;
const maxFileBytes = 10 * 1024 * 1024;
const filePart = 1024 * 1024;
const maxFontBytes = 64 * 1024 * 1024;

final class const AppRefused(final String message) implements Exception {
  @override
  String toString() => message;
}

void admit(Json tree) {
  final css = tree['css']! as Json;
  final scale = css['scale'];
  if (scale != null && (scale is! num || !(scale >= 0.1 && scale <= 10))) {
    throw const AppRefused('Its screen has an unknown scale.');
  }
  final pictures = (css['pictures'] as Json?) ?? const {};
  if (pictures.length > maxNodes) {
    throw const AppRefused('It has too many drawings.');
  }
  var left = maxParts;
  for (final picture in pictures.values) {
    left -= _parts(picture! as Json);
    if (left < 0) throw const AppRefused('Its drawings are too large.');
  }
  _parts(tree);
}

int _parts(Json tree) {
  final css = tree['css']! as Json;
  final styles = (css['styles']! as List).cast<Json>();
  final heavy = [for (final style in styles) _heavy[style] ??= _checked(style)];
  admitState(css);
  var (parts, effects, watched) = (0, 0, 0);
  void visit(Json node, int depth) {
    if (++parts > maxParts) throw const AppRefused('It has too many elements.');
    if (depth > maxDepth) throw const AppRefused('It nests too deeply.');
    if (node['id'] case final int id when id < 0 || id >= maxNodes) {
      throw const AppRefused('It has too many elements.');
    }
    if (node['props'] case {'ref': final Object? id}) {
      if (id is! int || ++watched > maxWatched) {
        throw const AppRefused('It uses more than $maxWatched elements.');
      }
    }
    if (node['props'] case final Json props) {
      for (final name in const ['choices', 'widest', 'plain']) {
        if (props[name] case final List<Object?> many
            when many.length > maxChoices) {
          throw const AppRefused(
            'A field offers more than $maxChoices choices.',
          );
        }
      }
    }
    final heavily = switch (node['s']) {
      final int style => heavy[style],
      _ => false,
    };
    final glides = switch (node['mv']) {
      null => false,
      [final List<Object?> times, final List<Object?> steps, List<Object?>()]
          when steps.length <= maxGlideSteps && _rise(times, steps.length) =>
        steps.any((step) => heavy[step! as int]),
      _ => throw const AppRefused('It moves in an unknown way.'),
    };
    if (heavily || glides) {
      if (++effects > maxEffects) {
        throw const AppRefused('Too many of its elements use effects.');
      }
    }
    if (node['type'] == 'filter' &&
        ((node['children'] as List?)?.length ?? 0) > maxFilterSteps) {
      throw const AppRefused('A <filter> has more than $maxFilterSteps steps.');
    }
    for (final child in (node['children'] as List?) ?? const []) {
      if (child is Json) visit(child, depth + 1);
    }
  }

  visit(tree, 1);
  return parts;
}

bool _rise(List<Object?> times, int steps) {
  if (steps == 0 || times.length != steps + 1 || times.first != 0) return false;
  for (var at = 1; at < times.length; at++) {
    if ((times[at - 1], times[at]) case (final num one, final num next)
        when next > one && next.isFinite) {
      continue;
    }
    return false;
  }
  return true;
}

void admitState(Json css) {
  _timers((css['timers'] as List?) ?? const []);
  _asks((css['asks'] as List?) ?? const []);
  _draws((css['draws'] as List?) ?? const []);
  if (css['read'] case final read?) {
    if (read case [final int _, final int _, final int from] when from >= 0) {
      return;
    }
    throw const AppRefused('It reads something unknown.');
  }
}

void _asks(List<Object?> asks) {
  if (asks.length > maxAsks) throw const AppRefused('It asks for too much.');
  for (final ask in asks) {
    final [turn, id, what, ...rest] = ask! as List;
    final sound = rest.every(
      (part) =>
          part == null ||
          part is bool ||
          part is num && part.isFinite ||
          part is String && part.length <= maxAskText,
    );
    if (turn is! int || id is! int || what is! String || !sound) {
      throw const AppRefused('It asks for something unknown.');
    }
  }
}

void _draws(List<Object?> draws) {
  for (final draw in draws) {
    if (draw case [int(), int(), final int width, final int height, List()]
        when width >= 0 && height >= 0 && width * height <= maxImagePixels) {
      if (width <= maxCanvasSide && height <= maxCanvasSide) continue;
    }
    throw const AppRefused('A canvas has too many pixels.');
  }
}

void _timers(List<Object?> timers) {
  if (timers.length > maxTimers) {
    throw const AppRefused('It runs more than $maxTimers timers.');
  }
  for (final timer in timers) {
    final [id, ms, ..._] = timer! as List;
    if (id is! int || number(ms) < minTimerMs || number(ms) > maxTimerMs) {
      throw const AppRefused('A timer runs too often.');
    }
  }
}

const _layered = {
  'mask-image',
  'border-image-source',
  'background-image',
  'filter',
  'backdrop-filter',
  'box-shadow',
  'text-shadow',
};

final _heavy = Expando<bool>();

bool _checked(Json style) {
  var moved = false;
  if (!_finite(style)) throw const AppRefused('A style holds no real number.');
  for (final name in _layered) {
    if (style[name] case final List<Object?> layers
        when layers.length > maxLayers) {
      throw AppRefused('$name has more than $maxLayers layers.');
    }
  }
  for (final layer in [
    ...?style['mask-image'] as List?,
    ...?style['border-image-source'] as List?,
    ...?style['background-image'] as List?,
  ]) {
    if (layer case {'s': final List<Object?> stops}
        when stops.length > maxStops) {
      throw const AppRefused('A gradient has more than $maxStops stops.');
    }
  }
  for (final frames in (style['animation-frames'] as List?) ?? const []) {
    for (final frame in frames as List) {
      if (_checked((frame as List)[1] as Json)) moved = true;
    }
  }
  bool some(String name) => (style[name] as List?)?.isNotEmpty ?? false;
  return moved ||
      some('filter') && !_tints(style['filter']! as List) ||
      some('backdrop-filter') ||
      (style['mix-blend-mode'] ?? 'normal') != 'normal' ||
      some('mask-image');
}

bool _tints(List<Object?> filters) =>
    filters.length <= maxTints &&
    filters.every(
      (filter) => switch (filter) {
        ['blur' || 'drop-shadow' || 'url', ...] => false,
        [String(), ...] => true,
        _ => false,
      },
    );

bool _finite(Object? value) => switch (value) {
  num() => value.isFinite,
  List() => value.every(_finite),
  Map() => value.values.every(_finite),
  _ => true,
};
