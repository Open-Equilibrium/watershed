import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart' show StringCharacters;

import '../../theme/families.dart';
import 'css_limits.dart';
import 'css_symbols.dart';
import 'css_value.dart';

typedef FontHead = ({double ascent, double descent, double gap});

FontHead? headOf(Uint8List font) {
  final data = ByteData.sublistView(font);
  int? table(String name) {
    if (font.length < 12) return null;
    for (var at = 12; at + 16 <= font.length; at += 16) {
      if ((at - 12) ~/ 16 >= data.getUint16(4)) return null;
      if (String.fromCharCodes(font, at, at + 4) != name) continue;
      final start = data.getUint32(at + 8);
      return start + 36 <= font.length ? start : null;
    }
    return null;
  }

  final (head, lines) = (table('head'), table('hhea'));
  if (head == null || lines == null) return null;
  final units = data.getUint16(head + 18);
  if (units == 0) return null;
  double share(int at) => _fixed(data.getInt16(lines + at) / units);
  return (ascent: share(4), descent: -share(6), gap: share(8));
}

double _fixed(double part) => (part * 65536).roundToDouble() / 65536;

double shareOf(double part) {
  double snapped(int units) => (part * units).roundToDouble() / units;
  final exact = [
    for (final units in const [1000, 2048]) snapped(units),
  ];
  exact.sort((a, b) => (a - part).abs().compareTo((b - part).abs()));
  return (exact.first - part).abs() < 1e-6 ? exact.first : _fixed(part);
}

double wholeOf(double pixels) => (pixels + 1e-6).roundToDouble();

final class CssFace(
  final String family,
  Json made, {
  final int? weight,
  final bool italic = false,
  FontHead? head,
}) {
  this
    : ranges = [
        for (final pair in (made['ranges'] as List? ?? const []).take(
          maxRanges,
        ))
          if (pair case [final int low, final int high]) (low, high),
      ],
      adjust = number(made['adjust'], 1).clamp(0, 10),
      ascent = _share(made['ascent']) ?? head?.ascent,
      descent = _share(made['descent']) ?? head?.descent,
      gap = _share(made['gap']) ?? head?.gap;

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

typedef FontPick = ({
  List<String> families,
  CssFace? face,
  FaceWish? wish,
  double scale,
});

final class const CssFonts([
  final Map<int, CssFace> _own = const {},
  final Map<int, String> _lent = const {},
]) {
  static final _single = Float32List(1);

  static double _short(double value) => (_single..[0] = value)[0];

  static double cast(double size) =>
      _short(_short(size) * 100).floorToDouble() / 100;

  static const system = '.AppleSystemUIFont';
  static const systemUnits = 2048.0;
  static const indianUnits = 1000.0;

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

  static const _tops = {
    'apple chancery': 0.7930,
    'papyrus': 0.7104,
    'helvetica': 0.8152,
    'courier': 0.7860,
    'arial': 0.7758,
    'times new roman': 0.7626,
    'georgia': 0.7772,
    'verdana': 0.7874,
    'tahoma': 0.7874,
    'trebuchet ms': 0.7824,
    'courier new': 0.7648,
    'menlo': 0.7598,
    'avenir': 0.7548,
    'futura': 0.7604,
    'gill sans': 0.7502,
    'impact': 0.8760,
    'comic sans ms': 0.7328,
    'lucida grande': 0.7928,
    'hoefler text': 0.7456,
    'american typewriter': 0.7934,
    'andale mono': 0.7770,
    'arial narrow': 0.7758,
    'noteworthy': 0.7494,
    'snell roundhand': 0.7778,
    'brush script mt': 0.7084,
    'big caslon': 0.7424,
    'cochin': 0.7402,
    'rockwell': 0.7566,
    'superclarendon': 0.7750,
    'phosphate': 0.9752,
  };

  static double? topOf(String family) => _tops[family.toLowerCase()];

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
    indian: (1000, [(12, 38), (17, 20), (28, 0), (34, -10)]),
    'PingFang': (
      1000,
      [
        ...[(11, 22), (12, 21), (13, 20), (16, 20), (17, 19), (20, 19)],
        ...[(22, 13), (28, 13), (32, 9), (36, 8), (50, 4)],
      ],
    ),
    'Skia': (2048, [(9, 15), (10, 0), (12, -5), (18, -25), (19, -25)]),
  };

  static bool tracked(String? family) =>
      family != system &&
      _tracks.containsKey(family?.replaceFirst(_region, ''));

  static final _region = RegExp(r' (SC|TC|HK|MO)$');

  static const _whole = {
    'Songti',
    'STSong',
    'Heiti',
    'PingFang',
    'AppleMyungjo',
  };

  static bool halves(String family) =>
      !_whole.contains(family.replaceFirst(_region, ''));

  double track(String family, double size) =>
      switch (_tracks[family] ?? _tracks[family.replaceFirst(_region, '')]) {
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

  static const _heavier = {
    'Helvetica Neue': {600: 700},
    'Seravek': {600: 700},
    'Futura': {600: 700},
    'YuGothic': {600: 700},
    'YuKyokasho': {600: 700},
    'YuKyokasho Yoko': {600: 700},
    'YuMincho': {700: 800},
    'YuMincho +36p Kana': {700: 800},
    'Avenir': {600: 900, 700: 900, 800: 900, 900: 800},
    'Avenir Next': {300: 200},
    'Avenir Next Condensed': {300: 200},
    'Charter': {800: 900},
    'Gill Sans': {800: 900},
    'Optima': {800: 900},
    'Snell Roundhand': {800: 900},
    'Iowan Old Style': {800: 900},
    'Superclarendon': {800: 900},
    'Hiragino Sans': {
      300: 400,
      400: 500,
      500: 600,
      600: 700,
      700: 800,
      800: 900,
    },
  };

  static const own = 'app-font-';

  static const _black = {
    system,
    'Papyrus',
    'Avenir',
    'Avenir Next',
    'Avenir Next Condensed',
    'Gill Sans',
    'Optima',
    'Charter',
    'Snell Roundhand',
    'Iowan Old Style',
    'Superclarendon',
    'Hiragino Sans',
  };

  static int hundreds(String family, double weight) {
    final wanted = (weight / 100).round().clamp(1, 9) * 100;
    final most = _black.contains(family) || family.startsWith(own) ? 900 : 800;
    return _heavier[family]?[wanted] ?? math.min(wanted, most);
  }

  static bool leans(String family, double weight, {required bool wanted}) =>
      family == 'Marker Felt' ? weight < 600 : wanted;

  static const _none = 'No such font';

  static final _there = <(Families, String), bool>{};

  static bool _has(String family) {
    if (_there.length > maxShapes) _there.clear();
    final families = Families.system;
    return _there[(families, family)] ??=
        family.startsWith(own) || families.holds(family);
  }

  static final _present = <String, bool>{};

  static final _shaped = <(String, String), bool>{};

  bool shapes(String family, String feature, {String sample = _sample}) {
    if (_shaped.length > maxShapes) _shaped.clear();
    return _shaped[(family, feature)] ??=
        _wide(family, last, feature: feature, sample: sample) !=
        _wide(family, last, sample: sample);
  }

  static final _hyphens = <String, String>{};

  String hyphen(String family) {
    if (_hyphens.length > maxShapes) _hyphens.clear();
    return _hyphens[family] ??=
        _wide(family, 'Menlo', sample: '\u2010') ==
            _wide(family, 'Helvetica', sample: '\u2010')
        ? '\u2010'
        : '-';
  }

  static const _sampled = 100.0;
  static const _sample = 'mmmmiiiiilW0';

  static (double, double, double) _boxed(
    String family,
    String sample, [
    String other = last,
  ]) {
    final made = _made(family, other, sample: sample);
    final line = made.computeLineMetrics().first;
    made.dispose();
    return (line.width, line.ascent, line.descent);
  }

  static double _wide(
    String family,
    String other, {
    String? feature,
    String sample = _sample,
    double apart = 0,
  }) {
    final made = _made(
      family,
      other,
      feature: feature,
      sample: sample,
      apart: apart,
    );
    final width = made.maxIntrinsicWidth;
    made.dispose();
    return width;
  }

  static ui.Paragraph _made(
    String family,
    String other, {
    required String sample,
    String? feature,
    double apart = 0,
  }) {
    final builder = ui.ParagraphBuilder(ui.ParagraphStyle())
      ..pushStyle(
        ui.TextStyle(
          fontFamily: _has(family) ? family : _none,
          fontFamilyFallback: [if (_has(other)) other],
          fontSize: _sampled,
          letterSpacing: apart,
          fontFeatures: [if (feature != null) ui.FontFeature(feature)],
        ),
      )
      ..addText(sample);
    return builder.build()
      ..layout(const ui.ParagraphConstraints(width: .infinity));
  }

  static final _gaps = <(String, String), int>{};

  int gaps(String word, [String family = system]) {
    if (_gaps.length > maxShapes) _gaps.clear();
    return _gaps[(word, family)] ??= math.max(
      1,
      ((_wide(family, last, sample: word, apart: 10) -
                  _wide(family, last, sample: word)) /
              10)
          .round(),
    );
  }

  static bool _lettered(int code) =>
      code > 0x20 && code < 0x530 || code >= 0x2000 && code < 0x2e00;

  static const _others = ['Helvetica', 'Hiragino Sans', 'Apple Symbols'];

  static final _covered = <(String, int), bool>{};

  static bool _covers(String family, int code) {
    if (_covered.length > maxShapes) _covered.clear();
    final sample = switch (code) {
      >= 0x30 && < 0x3a => '0123456789',
      >= 0x41 && < 0x5b || >= 0x61 && < 0x7b => 'AbcdefgMnoprstuWxyz',
      _ => String.fromCharCode(code),
    };
    return _covered[(family, sample.runes.first)] ??= () {
      final wide = _wide(family, 'Menlo', sample: sample);
      if (code >= 0x2000 && wide == _wide(emojiFont, 'Menlo', sample: sample)) {
        return false;
      }
      return _others.every(
        (other) => _wide(family, other, sample: sample) == wide,
      );
    }();
  }

  bool lacks(String family, int code) =>
      code >= 0x2000 && _lettered(code) && !_covers(family, code);

  static final _missed = <(String, int), bool>{};

  static bool _everywhere(int code) => code < 0x370 || isCommon(code);

  bool misses(List<String> families, int code) {
    if (_everywhere(code)) return false;
    if (_missed.length > maxShapes) _missed.clear();
    final first = families.first;
    return _missed[(first, code)] ??=
        _boxed(first, .fromCharCode(code)) == _boxed(first, '\uffff');
  }

  static final _composed = <(String, String), bool>{};

  static bool _composes(String family, Iterable<int> codes) {
    if (codes.length < 2 || codes.length > 16) return false;
    if (_composed.length > maxShapes) _composed.clear();
    final letter = String.fromCharCodes(codes);
    return _composed[(family, letter)] ??= () {
      final apart = codes.fold(
        0.0,
        (sum, code) => sum + _boxed(family, .fromCharCode(code)).$1,
      );
      return (_boxed(family, letter).$1 - apart).abs() > 0.01;
    }();
  }

  Set<int> lacking(List<Object?> faces, String text) {
    final found = <int>{};
    var start = 0;
    for (final letter in text.characters) {
      final codes = letter.runes.toList();
      final picks = [
        for (final (at, code) in codes.indexed)
          pick(
            faces,
            code,
            emoji: at + 1 < codes.length && codes[at + 1] == 0xfe0f,
          ).families,
      ];
      final missed = [
        for (final (at, code) in codes.indexed)
          if (misses(picks[at], code)) start + at,
      ];
      final marks = missed.where((at) => isMark(codes[at - start]));
      final family = picks.first.first;
      final whole =
          marks.length < missed.length &&
          picks.every((families) => families.first == family) &&
          _composes(family, codes.where((code) => !isMark(code)));
      found.addAll(whole ? marks : missed);
      start += codes.length;
    }
    return found;
  }

  static const _lenders = [
    'Hiragino Sans',
    'Hiragino Mincho ProN',
    'PingFang SC',
    'Apple SD Gothic Neo',
    'Lucida Grande',
    'Apple Symbols',
    'Zapf Dingbats',
    'STIX Two Math',
    'Menlo',
  ];

  static final _homes = <(String, int), String?>{};

  static final _held = <(String, int), bool>{};

  static bool _holds(String family, int code) {
    if (_held.length > maxShapes) _held.clear();
    return _held[(family, code)] ??= () {
      final sign = String.fromCharCode(code);
      final (_, up, down) = _boxed(family, ' ');
      final (wide, above, below) = _boxed(family, sign);
      return up == above &&
          down == below &&
          _others.every((other) => _boxed(family, sign, other).$1 == wide);
    }();
  }

  static String? _homeOf(int code, String base) {
    if (_homes.length > maxShapes) _homes.clear();
    return _homes[(base, code)] ??=
        symbolFont(code, base, system: base == system) ??
        _lenders
            .where(
              (font) =>
                  _boxed(font, .fromCharCode(code)) ==
                      _boxed(base, .fromCharCode(code)) &&
                  _holds(font, code),
            )
            .firstOrNull;
  }

  bool _borrows(List<Object?> faces, int code) {
    final families = pick(faces, code).families;
    final base = families.first;
    if (base == system && symbolFont(code, base, system: true) != null) {
      return true;
    }
    return !families
        .take(math.max(1, families.length - 1))
        .takeWhile((family) => family != symbolFont(code, base, system: false))
        .any((family) => _holds(family, code));
  }

  CssFonts lending(List<Object?> faces, String text) {
    final lent = <int, String>{};
    for (final run in scriptRuns(text)) {
      var waiting = [
        for (final code in run)
          if (_borrows(faces, code)) code,
      ];
      while (waiting.length > 1) {
        final base = pick(faces, waiting.first).families.first;
        final home = _homeOf(waiting.first, base);
        final rest = <int>[];
        for (final code in waiting.skip(1)) {
          if (home != null && isSign(code) && _holds(home, code)) {
            lent.putIfAbsent(code, () => home);
          } else {
            rest.add(code);
          }
        }
        waiting = rest;
      }
    }
    return lent.isEmpty ? this : CssFonts(_own, lent);
  }

  String? tracksFor(int code) =>
      tracksOf(code) ?? (_lettered(code) && _covers(system, code) ? '' : null);

  static bool _exists(String family) {
    if (_present.length > maxShapes) _present.clear();
    return _has(family) &&
        (_present[family] ??=
            _generic.containsValue(family) ||
            _wide(family, 'Courier') == _wide(family, last) ||
            _scripts.any(
              (text) => _wide(family, last, sample: text) != _bare(text),
            ));
  }

  static const _scripts = [
    '0123456789',
    'بسم الله',
    'שלום',
    'नमस्ते',
    'สวัสดี',
    'গতকাল',
    '☺→■',
  ];

  static final _plain = <String, double>{};

  static double _bare(String text) =>
      _plain[text] ??= _wide(_none, last, sample: text);

  static final _spelled = {
    for (final name in [
      ..._heavier.keys,
      ..._black,
      ..._tracks.keys,
      ...raised,
      ...serifFonts,
      'Marker Felt',
    ])
      name.toLowerCase(): name,
    'blinkmacsystemfont': system,
    ..._generic,
  };

  String _named(String family) => _spelled[family.toLowerCase()] ?? family;

  static EmojiWay? _wayOf(List<Object?> faces) =>
      faces.firstOrNull is EmojiWay ? faces.first! as EmojiWay : null;

  bool varies(List<Object?> faces, String text) =>
      text.runes.any(_wayOf(faces)?.takes ?? (_) => false) ||
      _lent.isNotEmpty ||
      text.runes.any(isSymbol) ||
      ranged(faces) ||
      _defers(faces, text) ||
      text.runes.any(
        (code) =>
            !_everywhere(code) && misses(pick(faces, code).families, code),
      );

  bool _defers(List<Object?> faces, String text) {
    final first = pick(faces, 0x20).families.first;
    if (first == system || faces.length < 2 && !tracked(first)) return false;
    return text.runes.any(
      (code) => _lettered(code) && pick(faces, code).families.first != first,
    );
  }

  bool owns(List<Object?> faces, int code) =>
      _lettered(code) && _covers(pick(faces, code).families.first, code);

  double tallness(List<Object?> faces, int code, String language) {
    final hangul = isHangul(code);
    if (code < 0x2e80 && !hangul) return 1;
    final families = pick(faces, code).families;
    if (!hangul && families.any(isWide)) return 1;
    final base = families.first;
    if (language.startsWith('ko')) return koreanTallness;
    if (hangul) {
      return base == system || serifFonts.contains(base) ? 1 : koreanTallness;
    }
    final own = language.startsWith('ja') || language.startsWith('zh');
    return base == system && !own ? interfaceScale : 1;
  }

  bool ranged(List<Object?> faces) => faces.any(
    (entry) =>
        entry is List &&
        (entry.firstOrNull as List? ?? const []).any(
          (index) => _own[index]?.ranges.isNotEmpty ?? false,
        ),
  );

  bool isSystem(List<Object?> faces) =>
      pick(faces, 0x20).families.first == system;

  FontPick pick(List<Object?> faces, int code, {bool emoji = false}) {
    final way = _wayOf(faces);
    emoji = emoji || (way?.draws(code) ?? false);
    final families = <String>[if (emoji && _has(emojiFont)) emojiFont];
    CssFace? first;
    FaceWish? wish;
    var scale = 1.0;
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
    final later = families.indexOf(system);
    if (later > 0 &&
        _lettered(code) &&
        _covers(system, code) &&
        !families.take(later).any((family) => _covers(family, code))) {
      families.removeRange(0, later);
    }
    if (_lettered(code) &&
        tracked(families.firstOrNull) &&
        !_covers(families.first, code) &&
        families
            .skip(1)
            .followedBy([last])
            .any((next) => _covers(next, code))) {
      families.removeAt(0);
    }
    if (!emoji) {
      final base = families.firstOrNull ?? last;
      final own = base == system;
      final symbol =
          _lent[code] ?? symbolFont(code, base, system: own, way: way);
      if (symbol != null && _has(symbol)) {
        families.insert(own ? 0 : families.length, symbol);
        if (own && symbol == interfaceFont) scale = interfaceScale;
      }
    }
    if (!families.contains(last) && _has(last)) families.add(last);
    if (families.isEmpty) families.add(system);
    return (families: families, face: first, wish: wish, scale: scale);
  }
}
