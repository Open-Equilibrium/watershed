import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';

import 'tokens.g.dart';

enum ChatWidth {
  comfortable('Comfortable', WsMetrics.widthReading),
  wide('Wide', 1152),
  full('Full', double.infinity);

  const ChatWidth(this.label, this.width);

  final String label;
  final double width;

  double get bubble => (width.isFinite ? width : wide.width) * 0.8;
}

const contrastMin = 50;
const contrastMax = 200;
const contrastDefault = 100;

enum LookFont {
  prompt(WsMetrics.fsUi, 12, 20),
  code(WsMetrics.fsCode, 10, 18),
  terminal(WsMetrics.fsMono, 8, 20);

  const LookFont(this.size, this.min, this.max);

  final double size;
  final int min;
  final int max;
}

typedef FontPick = ({String family, double size});

@immutable
class Look {
  const Look({
    this.interfaceFont = '',
    this.separateFonts = false,
    this.picks = const {},
    this.chatWidth = ChatWidth.comfortable,
    this.contrast = contrastDefault,
  });

  factory Look.fromJson(Object? json) {
    if (json is! Map<String, Object?>) return const Look();
    final contrast = json['contrast'];
    return Look(
      interfaceFont: _family(json['interfaceFont']),
      separateFonts: json['separateFonts'] == true,
      picks: {for (final font in LookFont.values) font: ?_pick(font, json)},
      chatWidth:
          ChatWidth.values.asNameMap()[json['chatWidth']] ??
          ChatWidth.comfortable,
      contrast:
          contrast is int && contrast >= contrastMin && contrast <= contrastMax
          ? contrast
          : contrastDefault,
    );
  }

  final String interfaceFont;
  final bool separateFonts;
  final Map<LookFont, FontPick> picks;
  final ChatWidth chatWidth;
  final int contrast;

  FontPick picked(LookFont font) =>
      picks[font] ?? (family: '', size: font.size);

  FontPick used(LookFont font) => switch (font) {
    LookFont.code => picked(font),
    _ when separateFonts => picked(font),
    LookFont.prompt => (family: '', size: font.size),
    LookFont.terminal => picked(LookFont.code),
  };

  List<String> get codeFonts => _stack(used(LookFont.code).family, 'Menlo');

  List<String> get terminalFonts => _stack(used(LookFont.terminal).family);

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
