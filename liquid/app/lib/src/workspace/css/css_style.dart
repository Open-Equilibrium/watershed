import 'dart:ui';

import 'package:flutter/widgets.dart' show StringCharacters, TextStyle;
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_caps.dart';
import 'css_case.dart';
import 'css_fonts.dart';
import 'css_halves.dart';
import 'css_justify.dart';
import 'css_path.dart';
import 'css_symbols.dart';
import 'css_transform.dart';
import 'css_value.dart';

const compositing = {
  'transform',
  'translate',
  'rotate',
  'scale',
  'opacity',
  'filter',
};

const sides = ['left', 'top', 'right', 'bottom'];

const _layoutNames = {
  'display',
  'position',
  'box-sizing',
  'overflow-x',
  'overflow-y',
  'width',
  'height',
  'top',
  'right',
  'bottom',
  'left',
  'row-gap',
  'column-gap',
  'justify-content',
  'aspect-ratio',
  'float',
  'shape-outside',
  'clear',
  'appearance',
  'field-sizing',
  'scrollbar-width',
  'direction',
  'writing-mode',
};

bool _forLetters(String name) =>
    name.startsWith('font-') || name == 'letter-spacing' || name == 'direction';

bool _forLayout(String name) =>
    _layoutNames.contains(name) ||
    name.startsWith('margin-') ||
    name.startsWith('padding-') ||
    name.startsWith('min-') ||
    name.startsWith('max-') ||
    name.startsWith('flex-') ||
    name.startsWith('grid-') ||
    name.startsWith('align-') ||
    name.startsWith('justify-') ||
    name.startsWith('contain') ||
    name.startsWith('border-') &&
        (name.endsWith('-width') || name.endsWith('-style'));

bool _forWords(String name) =>
    const {
      'line-height',
      'letter-spacing',
      'word-spacing',
      'word-break',
      'line-break',
      'white-space',
      'overflow-wrap',
      'text-align',
      'text-overflow',
      'line-clamp',
      'text-indent',
      'text-align-last',
      'tab-size',
      'hyphens',
      'direction',
      'writing-mode',
      'text-orientation',
      'text-combine-upright',
      'unicode-bidi',
      'vertical-align',
    }.contains(name) ||
    name.startsWith('text-wrap') ||
    name.startsWith('font-');

const _inherited = [
  'hyphens',
  'line-break',
  'ruby-',
  'color',
  'font-',
  'line-height',
  'letter-spacing',
  'word-',
  'text-align',
  'text-indent',
  'text-transform',
  'text-shadow',
  'text-rendering',
  'text-underline-offset',
  'text-decoration-skip-ink',
  'text-wrap',
  '-webkit-text-',
  'tab-size',
  'direction',
  'writing-mode',
  'text-orientation',
  'text-combine-upright',
  'text-emphasis-',
  'zoom',
  'white-space',
  'overflow-wrap',
  'visibility',
  'cursor',
  'pointer-events',
  'list-style-',
  'caret-color',
  'border-collapse',
  'border-spacing',
];

final _spaces = RegExp(r'\s+|\S+');

final class CssStyle(final Json map) {
  String str(String name, [String fallback = '']) =>
      map[name] is String ? map[name]! as String : fallback;

  double n(String name, [double fallback = 0]) => number(map[name], fallback);

  List<Object?> list(String name) =>
      map[name] is List ? map[name]! as List<Object?> : const [];

  Object? cycled(String name, int index) {
    final values = list(name);
    return values.isEmpty ? null : values[index % values.length];
  }

  String cased(String text, {String? before}) {
    final spoken = map['font-locale'] as String?;
    return switch (str('text-transform')) {
      'uppercase' => inUpper(text, spoken),
      'lowercase' => inLower(text, spoken),
      'capitalize' => inTitle(text, spoken, before: before),
      _ => text,
    };
  }

  late final String display = str('display', 'inline');
  late final String position = str('position', 'static');
  late final Color colour = colourOf(map['color']) ?? const Color(0xff000000);
  late final Color? background = () {
    final colour = colourOf(map['background-color']);
    return colour == null || colour.a == 0 ? null : colour;
  }();
  late final double opacity = n('opacity', 1).clamp(0, 1);
  late final double fontSize = n('font-size', 16);
  late final Locale? locale = switch (map['font-locale']) {
    final String tag when _tag.hasMatch(tag) => .fromSubtags(
      languageCode: tag.split('-').first.toLowerCase(),
      scriptCode: tag
          .split('-')
          .skip(1)
          .where((part) => part.length == 4)
          .firstOrNull,
      countryCode: tag
          .split('-')
          .skip(1)
          .where((part) => part.length == 2)
          .firstOrNull,
    ),
    _ => null,
  };
  static final _tag = RegExp(r'^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8}){0,3}$');

  late final double tracking = resolve(map['letter-spacing'], fontSize);
  late final bool hidden = display == 'none';
  late final bool visible = str('visibility', 'visible') == 'visible';
  late final bool touchable = str('pointer-events', 'auto') != 'none';
  late final int? z = switch (map['z-index']) {
    final num z => z.clamp(-0x7fffffff, 0x7fffffff).round(),
    _ => null,
  };
  late final bool loose = position == 'absolute' || position == 'fixed';
  late final bool positioned = position != 'static';
  late final bool transformed =
      list('transform').isNotEmpty ||
      list('translate').isNotEmpty ||
      list('rotate').isNotEmpty ||
      list('scale').isNotEmpty;
  late final double perspective = n('perspective');
  late final bool deepens =
      str('transform-style') == 'preserve-3d' &&
      !clipsX &&
      !clipsY &&
      opacity >= 1 &&
      filters.isEmpty &&
      backdrop.isEmpty &&
      blend == null &&
      !masked &&
      clip.isEmpty &&
      !cut &&
      str('isolation') != 'isolate';
  late final List<Object?> filters = list('filter');
  late final List<Object?> backdrop = list('backdrop-filter');
  late final BlendMode? blend = _blend(str('mix-blend-mode', 'normal'));
  late final bool masked = list('mask-image').any((layer) => layer != null);
  late final List<Object?> clip = list('clip-path');
  late final bool cut = loose && list('clip').isNotEmpty;
  late final Path outline = svgPath(
    '${clip.first == 'in' ? (clip[2]! as List)[1] : clip[1]}',
  );
  late final double zoom = n('zoom', 1);
  late final FilterQuality sampling = switch (str('image-rendering')) {
    'pixelated' || 'crisp-edges' => .none,
    _ => .medium,
  };
  late final bool holds = map['holds'] == true;
  late final bool lays = display.endsWith('flex') || display.endsWith('grid');
  late final bool rtl = str('direction') == 'rtl';

  late final bool vertical = str('writing-mode') == 'vertical-rl';

  bool get combined => vertical && str('text-combine-upright') == 'all';

  late final bool upended = str('writing-mode').startsWith('vertical');

  late final CssStyle across = CssStyle(
    {...map, if (combined) 'letter-spacing': 0}..remove('writing-mode'),
  );

  (double, CssStyle)? _enlarged;

  CssStyle enlarged(double by) {
    if (_enlarged case (final known, final style) when known == by) {
      return style;
    }
    final made = CssStyle({
      ...map,
      for (final name in const ['letter-spacing', 'word-spacing'])
        name: resolve(map[name], fontSize) * by,
      'font-size': fontSize * by,
      'zoom': zoom * by,
    });
    _enlarged = (by, made);
    return made;
  }

  late final CssStyle upright = CssStyle({
    ...across.map,
    'letter-spacing': 0,
    'font-features': [
      ...list('font-features'),
      ['vert', 1],
    ],
  });

  late final double leaning = switch (str('text-align')) {
    'center' => 0.5,
    'left' => 0,
    'right' => 1,
    'end' => rtl ? 0 : 1,
    _ => rtl ? 1 : 0,
  };
  late final bool raggedEnd =
      str('text-align') != 'justify' &&
      leaning == (rtl ? 1 : 0) &&
      const {'auto', 'start'}.contains(str('text-align-last', 'auto'));

  late final bool filled =
      (background?.a ?? 0) > 0 || list('background-image').isNotEmpty;

  late final Color inked = colourOf(map['-webkit-text-fill-color']) ?? colour;
  late final double strokeWidth = n('-webkit-text-stroke-width');
  late final Color strokeColour =
      colourOf(map['-webkit-text-stroke-color']) ?? colour;
  late final bool nowrap = const {
    'nowrap',
    'pre',
    'pre-line nowrap',
  }.contains(str('white-space'));
  late final bool clipsX = str('overflow-x', 'visible') != 'visible';
  late final bool clipsY = str('overflow-y', 'visible') != 'visible';
  late final bool scrollsX = const {
    'auto',
    'scroll',
  }.contains(str('overflow-x'));
  late final bool scrollsY = const {
    'auto',
    'scroll',
  }.contains(str('overflow-y'));
  late final bool scrolls = const {
    'hidden',
    'auto',
    'scroll',
  }.any((word) => word == map['overflow-x'] || word == map['overflow-y']);
  late final bool clipsText = list('background-clip').contains('text');

  late final bool turns = str('backface-visibility') == 'hidden';

  late final bool stacks =
      (positioned && z != null) ||
      position == 'fixed' ||
      position == 'sticky' ||
      opacity < 1 ||
      transformed ||
      perspective > 0 ||
      deepens ||
      filters.isNotEmpty ||
      backdrop.isNotEmpty ||
      blend != null ||
      masked ||
      clip.isNotEmpty ||
      cut ||
      str('isolation') == 'isolate' ||
      composited;

  late final bool composited =
      list('transition-property').any(
        (value) =>
            value == 'all' || value is List && value.any(compositing.contains),
      ) ||
      list('animation-frames').any(
        (frames) => (frames! as List).any(
          (frame) =>
              ((frame as List)[1] as Json).keys.any(compositing.contains),
        ),
      );

  bool houses({required bool fixed}) =>
      !fixed && positioned || filters.isNotEmpty;

  static const _unmoved = {
    'transform',
    'translate',
    'rotate',
    'scale',
    'perspective',
    'transform-style',
    'backface-visibility',
  };

  late final CssStyle flat = map.keys.any(_unmoved.contains)
      ? CssStyle({
          for (final MapEntry(:key, :value) in map.entries)
            if (!_unmoved.contains(key)) key: value,
        })
      : this;

  late final bool inlined = display.startsWith('inline') || display == 'ruby';

  bool get reads => display == 'ruby-text';

  bool get floats => !loose && str('float', 'none') != 'none';

  late final Json layout = () {
    final made = <String, Object?>{
      for (final MapEntry(:key, :value) in map.entries)
        if (_forLayout(key) && !key.endsWith('-style')) key: value,
    };
    for (final side in sides) {
      final style = str('border-$side-style', 'none');
      if (style == 'none' || style == 'hidden') {
        made.remove('border-$side-width');
      } else {
        made['border-$side-width'] ??= 3 * zoom;
      }
    }
    if (position == 'static' &&
        (holds || transformed || filters.isNotEmpty || perspective > 0)) {
      made['position'] = 'relative';
    }
    return made;
  }();

  late final Json inherited = {
    for (final MapEntry(:key, :value) in map.entries)
      if (_inherited.any(key.startsWith)) key: value,
  };

  late final List<Json> _frames = [
    for (final frames in list('animation-frames'))
      for (final frame in frames! as List) (frame! as List)[1] as Json,
  ];

  late final bool vanishes = _frames.any((step) => step['display'] == 'none');

  late final CssStyle bare = CssStyle(inherited);

  late final CssStyle away = CssStyle({...map, 'display': 'none'});

  bool get owns => map['own-visibility'] == true;

  late final List<double> borderWidths = [
    for (final side in sides) number(layout['border-$side-width']),
  ];

  late final List<Color> borderColours = [
    for (final side in sides) colourOf(map['border-$side-color']) ?? colour,
  ];

  late final List<String> borderStyles = [
    for (final side in sides) str('border-$side-style', 'none'),
  ];

  late final bool bordered = borderWidths.any((width) => width > 0);

  late final bool rounded = const [
    'border-top-left-radius',
    'border-top-right-radius',
    'border-bottom-right-radius',
    'border-bottom-left-radius',
  ].any((name) => list(name).any((value) => !same(value, 0)));

  RRect shape(Rect rect) {
    if (!rounded) return .fromRectAndRadius(rect, .zero);
    Radius corner(String name) {
      final pair = list('border-$name-radius');
      if (pair.isEmpty) return .zero;
      return .elliptical(
        resolve(pair[0], rect.width),
        resolve(pair[1], rect.height),
      );
    }

    return .fromRectAndCorners(
      rect,
      topLeft: corner('top-left'),
      topRight: corner('top-right'),
      bottomRight: corner('bottom-right'),
      bottomLeft: corner('bottom-left'),
    ).scaleRadii();
  }

  late final double? lineHeight = switch (map['line-height']) {
    final num times => ((fontSize * 64).round() * times + 1e-3).floor() / 64,
    {'px': final num px} => px.toDouble(),
    _ => null,
  };

  late final List<(Offset, num, Color)> textShadows = [
    for (final raw in list('text-shadow'))
      if (raw case [num x, num y, num blur, _, final colour, ...])
        (
          Offset(x.toDouble(), y.toDouble()),
          blur,
          colourOf(colour) ?? const Color(0xff000000),
        ),
  ];

  late final Json letters = {
    for (final MapEntry(:key, :value) in map.entries)
      if (_forLetters(key)) key: value,
  };

  late final Json words = {
    for (final MapEntry(:key, :value) in map.entries)
      if (_forWords(key)) key: value,
  };

  bool preserves(int char) => switch (str('white-space')) {
    'pre' || 'pre-wrap' => true,
    'pre-line' || 'pre-line nowrap' => char == 0x0a,
    _ => false,
  };

  late final List<Object?> faces = [
    ?EmojiWay.values.asNameMap()[str('font-variant-emoji')],
    ...map['font-faces'] is List ? list('font-faces') : list('font-family'),
  ];

  TextStyle text(
    CssFonts fonts, {
    Color? ink,
    double spread = 0,
    double? height,
    bool stroked = false,
    Paint? brush,
    int code = 0x20,
    bool emoji = false,
    bool strange = false,
    bool small = false,
    bool wide = false,
    Drift drift = undrifted,
  }) {
    final (:families, :face, :wish, :scale) = fonts.pick(
      faces,
      code,
      emoji: emoji,
    );
    final fontSize = CssFonts.cast(
      small ? (this.fontSize * smallCap).roundToDouble() : this.fontSize,
    );
    final size = fontSize / zoom;
    final weight = wish?.weight ?? n('font-weight', 400);
    final (thick, leaning) = switch ((face, wish)) {
      (final face?, final wish?) => (
        face.weight ?? (wish.bold ? 700 : 400),
        face.italic || wish.leaning,
      ),
      _ => (weight, slant == .italic),
    };
    final tracks = !strange
        ? ''
        : families.first == CssFonts.system
        ? fonts.tracksFor(code)
        : null;
    final track = switch (tracks) {
      null => 0.0,
      '' =>
        fonts.track(families.first, size) +
            (families.first == CssFonts.system ? drift.$1 : 0),
      indian => fonts.track(indian, size),
      _ => fonts.track(tracks, size),
    };
    return TextStyle(
      inherit: false,
      color: stroked || brush != null ? null : ink ?? inked,
      foreground:
          brush ??
          (stroked
              ? (Paint()
                  ..color = ink ?? strokeColour
                  ..style = .stroke
                  ..strokeWidth = strokeWidth)
              : null),
      fontSize: fontSize * (face?.adjust ?? scale),
      fontFamily: families.first,
      fontFamilyFallback: families.sublist(1),
      fontWeight:
          .values[CssFonts.hundreds(
                    fonts.lacks(families.first, code) ? '' : families.first,
                    thick.toDouble(),
                  ) ~/
                  100 -
              1],
      fontStyle:
          CssFonts.leans(families.first, thick.toDouble(), wanted: leaning)
          ? .italic
          : .normal,
      height: height,
      leadingDistribution: .even,
      letterSpacing: tracking + track * fontSize + (wide ? spread : 0),
      wordSpacing:
          resolve(map['word-spacing'], this.fontSize) + (wide ? 0 : spread),
      textBaseline: .alphabetic,
      locale: locale,
      fontFeatures: [
        for (final pair in list('font-features'))
          FontFeature(
            '${(pair! as List)[0]}',
            number((pair as List)[1]).round(),
          ),
      ],
      fontVariations: [
        if (tracks != '' && families.first == CssFonts.system) ...[
          FontVariation('wght', cutOf(code, weight)),
          FontVariation('opsz', size.clamp(17, isCursive(code) ? 80 : 27.99)),
        ] else ...[
          FontVariation('wght', weight),
          if (families.first == CssFonts.system)
            FontVariation('opsz', CssFonts.opticalSize(size)),
        ],
        if (wish != null) ...[
          FontVariation('wdth', wish.stretch),
          FontVariation('slnt', -wish.lean),
        ],
        for (final pair in list('font-variation-settings'))
          FontVariation('${(pair! as List)[0]}', number((pair as List)[1])),
      ],
    );
  }

  late final FontStyle slant = n('font-style') != 0 ? .italic : .normal;

  Iterable<(String, TextStyle)> spans(
    String text,
    CssFonts fonts, {
    Color? ink,
    double spread = 0,
    bool stroked = false,
    Paint? brush,
    Drift drift = undrifted,
    Set<int> strangers = const {},
  }) {
    final made = _spans(
      text,
      fonts,
      ink: ink,
      spread: spread,
      stroked: stroked,
      brush: brush,
      drift: drift,
      strangers: strangers,
    );
    return tracking == 0 || !text.runes.any(isJoining)
        ? _widened(made)
        : _joinedApart(text, made);
  }

  Iterable<(String, TextStyle)> _joinedApart(
    String text,
    Iterable<(String, TextStyle)> made,
  ) sync* {
    final flows = flowing(text);
    final cursive = text.runes.any(isCursive);
    var offset = 0;
    for (final (part, style) in made) {
      final word = style.copyWith(wordSpacing: style.wordSpacing! + tracking);
      TextStyle apart(int gaps) => style.copyWith(
        letterSpacing: style.letterSpacing! + (gaps - 1) * tracking,
      );
      final beside = [apart(0), style, apart(2)];
      bool blank(int index) =>
          index >= 0 && index < text.length && text[index] == ' ';
      TextStyle at(int index) =>
          !flows[offset + index] || !cursive && part[index] == ' '
          ? style
          : !cursive
          ? beside.first
          : part[index] == ' ' || isCursive(part.codeUnitAt(index))
          ? word
          : beside[(blank(offset + index - 1) ? 1 : 0) +
                (blank(offset + index + 1) ? 1 : 0)];
      var start = 0;
      for (var end = 1; end <= part.length; end++) {
        if (end < part.length && identical(at(end), at(start))) continue;
        yield (part.substring(start, end), at(start));
        start = end;
      }
      offset += part.length;
    }
  }

  Iterable<(String, TextStyle)> _widened(
    Iterable<(String, TextStyle)> made,
  ) sync* {
    var first = true;
    for (final (run, font) in made) {
      final more = font.wordSpacing ?? 0;
      if (more == 0 || !run.contains(_blanks)) {
        yield (run, font);
        continue;
      }
      final wide = font.copyWith(
        letterSpacing: font.letterSpacing! + more,
        wordSpacing: 0,
      );
      var from = 0;
      for (final blanks in _blanks.allMatches(run)) {
        final lost = first && blanks.start == 0 || blanks.end == run.length;
        if (!lost && blanks[0] == ' ') continue;
        if (blanks.start > from) {
          yield (run.substring(from, blanks.start), font);
        }
        yield (blanks[0]!, wide);
        from = blanks.end;
      }
      if (from < run.length) yield (run.substring(from), font);
      first = false;
    }
  }

  static final _blanks = RegExp('[ \\u00a0]+');

  Iterable<(String, TextStyle)> _spans(
    String text,
    CssFonts fonts, {
    required Color? ink,
    required double spread,
    required bool stroked,
    required Paint? brush,
    required Drift drift,
    required Set<int> strangers,
  }) sync* {
    final cursive = strangers.any(isCursive);
    final wide = spread != 0 && stretches(text);
    final bare = strangers.any(isDanda) && leadsWithDanda(text);
    TextStyle at(int code, bool emoji, {bool small = false}) => this.text(
      fonts,
      ink: ink,
      spread: spread,
      stroked: stroked,
      brush: brush,
      code: code,
      emoji: emoji,
      strange: strangers.contains(code),
      small: small,
      wide: wide,
      drift: drift,
    );
    final caps = this.caps;
    Iterable<(String, TextStyle)> cased(
      String run,
      int code, {
      bool emoji = false,
      bool half = false,
    }) sync* {
      final plain = half ? _half(at(code, emoji), fonts) : at(code, emoji);
      final style = cursive && !strangers.contains(code)
          ? _apart(plain)
          : plain;
      if (strangers.contains(code) && tracksOf(code) == indian) {
        final rest = style.copyWith(letterSpacing: 0);
        double drifted(String letter) => tracksOf(letter.runes.first) == indian
            ? drift.$2(letter) * style.fontSize!
            : 0;
        if (bare && isDanda(code)) {
          final size = CssFonts.opticalSize(fontSize / zoom);
          yield (
            run,
            style.copyWith(
              letterSpacing:
                  style.letterSpacing! +
                  drifted(run) -
                  dandaGap(size) * style.fontSize!,
            ),
          );
          return;
        }
        for (final word in _spaces.allMatches(run).map((word) => word[0]!)) {
          final letters = word.characters;
          if (word.runes.any(isLeading) ||
              letters.any((it) => isReph(it) || it.runes.length > 2) ||
              word.runes.first >= 0xc00) {
            final gaps = fonts.gaps(word);
            final whole =
                style.letterSpacing! * tracksIn(letters) +
                letters.fold(0.0, (sum, letter) => sum + drifted(letter));
            yield (word, style.copyWith(letterSpacing: whole / gaps));
            continue;
          }
          for (final letter in letters) {
            final first = String.fromCharCode(letter.runes.first);
            yield (
              first,
              style.copyWith(
                letterSpacing: style.letterSpacing! + drifted(letter),
              ),
            );
            if (letter.length > first.length) {
              yield (letter.substring(first.length), rest);
            }
          }
        }
        return;
      }
      if (caps == null &&
          style.letterSpacing != 0 &&
          run.runes.any((code) => isAccented(code) || isJoined(code))) {
        final family = style.fontFamily!;
        for (final part in _accented.allMatches(run).map((part) => part[0]!)) {
          final letter = part.runes.first;
          final gaps = isAccented(letter) || part.runes.any(isJoined)
              ? fonts.gaps(part, family)
              : 1;
          final borrowed =
              gaps == 1 && family == CssFonts.system && isPolytonic(letter);
          yield (
            part,
            style.copyWith(
              letterSpacing: borrowed ? tracking : style.letterSpacing! / gaps,
            ),
          );
        }
        return;
      }
      if (caps == null || fonts.shapes(style.fontFamily!, caps)) {
        yield (run, style);
        return;
      }
      for (final (index, (part, small)) in smallCaps(run, caps).indexed) {
        final own = small ? at(code, emoji, small: true) : style;
        yield (part, index.isEven ? own : _apart(own));
      }
    }

    final halves = halved(text);
    if (strangers.isEmpty && halves.isEmpty && !fonts.varies(faces, text)) {
      yield* cased(text, 0x20);
      return;
    }
    final run = StringBuffer();
    FontPick? held;
    var (first, shown, half) = (0x20, false, false);
    var offset = 0;
    final codes = text.runes.toList();
    late final lacking = fonts.lacking(faces, text);
    for (final (index, code) in codes.indexed) {
      final emoji = index + 1 < codes.length && codes[index + 1] == 0xfe0f;
      final pick = fonts.pick(faces, code, emoji: emoji);
      if (fonts.misses(pick.families, code) && lacking.contains(index)) {
        if (run.isNotEmpty) {
          yield* cased('$run', first, emoji: shown, half: half);
        }
        run.clear();
        held = null;
        final box = at(0x20, false);
        final mark = isMark(code);
        if (!mark) yield (missing, box);
        if (mark || code > 0xffff) {
          final rest = joiner * (mark && code > 0xffff ? 2 : 1);
          yield (rest, box.copyWith(letterSpacing: 0));
        }
        offset += code > 0xffff ? 2 : 1;
        continue;
      }
      final joins =
          held == null ||
          same(held.families, pick.families) &&
              strangers.contains(first) == strangers.contains(code);
      final joined = index > 0 && codes[index - 1] == 0x200d;
      final parted = bare && isDanda(code) != isDanda(first);
      final thin = halves.contains(offset);
      if ((parted || thin != half || !joins && !joined && !attached(code)) &&
          run.isNotEmpty) {
        yield* cased('$run', first, emoji: shown, half: half);
        run.clear();
      }
      if (run.isEmpty) {
        (first, held, shown, half) = (code, pick, emoji, thin);
      }
      run.writeCharCode(code);
      offset += code > 0xffff ? 2 : 1;
    }
    if (run.isNotEmpty) yield* cased('$run', first, emoji: shown, half: half);
  }

  static const _joined = r'\u0300-\u036f';
  static final _accented = RegExp(
    '[\\u1e00-\\u1fff][$_joined]*|[^\\u1e00-\\u1fff$_joined][$_joined]+'
    '|(?:[^\\u1e00-\\u1fff$_joined](?![$_joined]))+|[$_joined]+',
    unicode: true,
  );

  static TextStyle _half(TextStyle style, CssFonts fonts) =>
      fonts.shapes(style.fontFamily!, 'halt', sample: '、。')
      ? style.copyWith(
          fontFeatures: [...?style.fontFeatures, const FontFeature('halt')],
        )
      : style;

  static TextStyle _apart(TextStyle style) =>
      style.copyWith(fontSize: style.fontSize! * (1 + 1e-6));

  late final String? caps = str('font-synthesis-small-caps') == 'none'
      ? null
      : capsOf([
          for (final pair in list('font-features'))
            if (pair case [final String name, final num on] when on > 0) name,
        ]);

  static bool attached(int code) =>
      code >= 0x300 && code < 0x370 ||
      code >= 0xfe00 && code < 0xfe10 ||
      code == 0x20e3 ||
      code == 0x200d;

  Matrix4 transform(Rect box, {Offset usual = .zero, Matrix4? own}) {
    final size = box.size;
    final origin = switch (map['transform-origin']) {
      null => usual,
      final given => box.topLeft + positionOf(given, size),
    };
    final near = switch (map['transform-origin']) {
      [_, _, final Object depth] => resolve(depth, 0),
      _ => 0.0,
    };
    final turned = matrixOf(list('translate'), size)
      ..multiply(matrixOf(list('rotate'), size))
      ..multiply(matrixOf(list('scale'), size))
      ..multiply(own ?? matrixOf(list('transform'), size));
    evened(turned);
    return finite(
      .translationValues(origin.dx, origin.dy, near)
        ..multiply(turned)
        ..translateByDouble(-origin.dx, -origin.dy, -near, 1),
    );
  }
}

BlendMode? _blend(String name) => switch (name) {
  'multiply' => .multiply,
  'screen' => .screen,
  'overlay' => .overlay,
  'darken' => .darken,
  'lighten' => .lighten,
  'color-dodge' => .colorDodge,
  'color-burn' => .colorBurn,
  'hard-light' => .hardLight,
  'soft-light' => .softLight,
  'difference' => .difference,
  'exclusion' => .exclusion,
  'hue' => .hue,
  'saturation' => .saturation,
  'color' => .color,
  'luminosity' => .luminosity,
  'plus-lighter' => .plus,
  _ => null,
};

BlendMode blendOf(Object? name) => _blend('$name') ?? .srcOver;
