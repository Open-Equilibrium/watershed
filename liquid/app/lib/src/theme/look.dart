import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';

import 'families.dart';
import 'tokens.g.dart';

enum ChatWidth(final String label, final double width) {
  comfortable('Comfortable', WsMetrics.widthReading),
  wide('Wide', 1152),
  full('Full', .infinity);

  double get bubble => (width.isFinite ? width : wide.width) * 0.8;
}

const contrastMin = 50;
const contrastMax = 200;
const contrastDefault = 100;

enum LookFont(final double size, final int min, final int max) {
  prompt(WsMetrics.fsUi, 12, 20),
  code(WsMetrics.fsCode, 10, 18),
  terminal(WsMetrics.fsMono, 8, 20),
}

typedef FontPick = ({String family, double size});

@immutable
class const Look({
  final String interfaceFont = '',
  final bool separateFonts = false,
  final Map<LookFont, FontPick> picks = const {},
  final ChatWidth chatWidth = .comfortable,
  final int contrast = contrastDefault,
}) {
  factory Look.fromJson(Object? json) {
    if (json is! Map<String, Object?>) return const Look();
    final contrast = json['contrast'];
    return Look(
      interfaceFont: _family(json['interfaceFont']),
      separateFonts: json['separateFonts'] == true,
      picks: {for (final font in LookFont.values) font: ?_pick(font, json)},
      chatWidth: .values.asNameMap()[json['chatWidth']] ?? .comfortable,
      contrast:
          contrast is int && contrast >= contrastMin && contrast <= contrastMax
          ? contrast
          : contrastDefault,
    );
  }

  Look get drawn => copyWith(
    interfaceFont: _installed(interfaceFont),
    picks: {
      for (final MapEntry(key: font, value: (:family, :size)) in picks.entries)
        font: (family: _installed(family), size: size),
    },
  );

  FontPick picked(LookFont font) =>
      picks[font] ?? (family: '', size: font.size);

  FontPick used(LookFont font) => switch (font) {
    .code => picked(font),
    _ when separateFonts => picked(font),
    .prompt => (family: '', size: font.size),
    .terminal => picked(.code),
  };

  List<String> get codeFonts => _stack(used(.code).family, 'Menlo');

  List<String> get terminalFonts => _stack(used(.terminal).family);

  Look copyWith({
    String? interfaceFont,
    bool? separateFonts,
    Map<LookFont, FontPick>? picks,
    ChatWidth? chatWidth,
    int? contrast,
  }) => Look(
    interfaceFont: interfaceFont ?? this.interfaceFont,
    separateFonts: separateFonts ?? this.separateFonts,
    picks: picks ?? this.picks,
    chatWidth: chatWidth ?? this.chatWidth,
    contrast: contrast ?? this.contrast,
  );

  Look withPick(LookFont font, FontPick? pick) => copyWith(
    picks: {
      for (final other in picks.keys)
        if (other != font) other: picks[other]!,
      font: ?pick,
    },
  );

  Map<String, Object?> toJson() => {
    'interfaceFont': interfaceFont,
    'separateFonts': separateFonts,
    for (final MapEntry(key: font, value: pick) in picks.entries)
      font.name: {'family': pick.family, 'size': pick.size},
    'chatWidth': chatWidth.name,
    'contrast': contrast,
  };

  WsPalette contrasted(WsPalette palette, {required bool dark}) {
    if (contrast == contrastDefault) return palette;
    final base = contrast < 100 ? contrast / 100 : 1.0;
    final boost = contrast > 100 ? (contrast - 100) / 100 : 0.0;
    final target = dark ? const Color(0xFFFFFFFF) : const Color(0xFF000000);
    Color text(Color color) =>
        Color.lerp(Color.lerp(palette.card, color, base), target, boost)!;
    Color line(Color color) => Color.lerp(
      color.withValues(alpha: color.a * base),
      palette.text,
      boost / 4,
    )!;
    return palette.copyWith(
      text: text(palette.text),
      textMuted: text(palette.textMuted),
      textFaint: text(palette.textFaint),
      textPlaceholder: text(palette.textPlaceholder),
      textDisabled: text(palette.textDisabled),
      border: line(palette.border),
      borderStrong: line(palette.borderStrong),
    );
  }
}

String _installed(String family) =>
    family.isEmpty || Families.system.holds(family) ? family : '';

List<String> _stack(String family, [String? standard]) => [
  if (family.isNotEmpty) family else ?standard,
  ...WsMetrics.fontMono,
];

String _family(Object? json) => switch (json) {
  final String family when family.length <= fontFamilyMax => family,
  _ => '',
};

const fontFamilyMax = 200;

FontPick? _pick(LookFont font, Map<String, Object?> json) =>
    switch (json[font.name]) {
      {'family': final Object? family, 'size': final num size}
          when size >= font.min && size <= font.max =>
        (family: _family(family), size: size.toDouble()),
      _ => null,
    };
