// Generated from docs/design/tokens.css by scripts/design_tokens.py. Do not edit.
// ignore_for_file: type=lint

import 'package:flutter/animation.dart';
import 'package:flutter/painting.dart';

/// Type, spacing, radii, rows and motion shared by both themes.
abstract final class WsMetrics {
  static const List<String> fontUi = [
    'ui-sans-serif',
    '-apple-system',
    'BlinkMacSystemFont',
    'Segoe UI Variable Display',
    'Segoe UI',
    'Helvetica',
    'Apple Color Emoji',
    'Arial',
    'sans-serif',
  ];
  static const List<String> fontHeading = ['Liquid Serif', 'serif'];
  static const double headingAdjust = 1.09;
  static const List<String> fontMono = [
    'ui-monospace',
    'SFMono-Regular',
    'Menlo',
    'Consolas',
    'monospace',
  ];
  static const double fsTitle = 30;
  static const double lhTitle = 36;
  static const double fsDisplay = 40;
  static const double lhDisplay = 48;
  static const double fsH1 = 22;
  static const double lhH1 = 28;
  static const double fsH2 = 18;
  static const double lhH2 = 26;
  static const double fsH3 = 16;
  static const double lhH3 = 24;
  static const double fsProse = 16;
  static const double lhProse = 24;
  static const double fsUi = 14;
  static const double lhUi = 20;
  static const double lhComposer = 21;
  static const double fsSide = 14;
  static const double lhSide = 20;
  static const double fsCompact = 13;
  static const double lhCompact = 20;
  static const double fsSmall = 12;
  static const double lhSmall = 18;
  static const double lhSmallDense = 16;
  static const double fsCaption = 11;
  static const double lhCaption = 14;
  static const double fsMono = 13;
  static const double lhMono = 20;
  static const double fsCode = 13;
  static const double lhCode = 21;
  static const FontWeight fwRegular = FontWeight.w400;
  static const FontWeight fwMedium = FontWeight.w500;
  static const FontWeight fwSemibold = FontWeight.w600;
  static const FontWeight fwBold = FontWeight.w700;
  static const double space1 = 4;
  static const double space2 = 6;
  static const double space3 = 8;
  static const double space4 = 12;
  static const double space5 = 16;
  static const double space6 = 20;
  static const double space7 = 24;
  static const double space8 = 32;
  static const double radius = 6;
  static const double radiusRound = 999;
  static const double iconMd = 16;
  static const double iconSm = 14;
  static const double focusWidth = 2;
  static const double sizeButton = 28;
  static const double sizeSend = 32;
  static const double heightChip = 26;
  static const double rowNav = 28;
  static const double rowSide = 32;
  static const double rowMenu = 32;
  static const double widthSide = 240;
  static const double widthMenu = 256;
  static const double widthTab = 200;
  static const double widthTabMin = 120;
  static const double widthReading = 708;
  static const double widthVersion = 80;
  static const double widthTime = 140;
  static const double widthAuthor = 192;
  static const double widthConnection = 120;
  static const double widthCommandEntry = 178;
  static const double heightCommandEntry = 28;
  static const double rowHeader = 44;
  static const double rowTable = 34;
  static const double reviewMargin = 56;
  static const Duration motionFast = Duration(milliseconds: 120);
  static const Duration motionPanel = Duration(milliseconds: 200);
  static const Duration tooltipWait = Duration(milliseconds: 600);
  static const double glassBlur = 12;
  static const double seamBlur = 7;
  static const double seamLight = 1.5;
  static const Cubic ease = Cubic(0, 0, 0.2, 1);
  static const Duration motionSeam = Duration(milliseconds: 1700);
  static const Cubic easeSeam = Cubic(0.3, 0.1, 0.25, 1);
}

/// The colors and shadows of one theme.
final class WsPalette {
  const WsPalette({
    required this.chrome,
    required this.card,
    required this.subtle,
    required this.surface,
    required this.hover,
    required this.hoverCard,
    required this.field,
    required this.selected,
    required this.border,
    required this.borderStrong,
    required this.text,
    required this.textMuted,
    required this.textFaint,
    required this.accent,
    required this.onAccent,
    required this.accentSubtle,
    required this.person,
    required this.tide,
    required this.tideUnder,
    required this.seam,
    required this.seamGlow,
    required this.seamTip,
    required this.focus,
    required this.key,
    required this.onKey,
    required this.success,
    required this.successSubtle,
    required this.warning,
    required this.warningSubtle,
    required this.warningBorder,
    required this.danger,
    required this.dangerSubtle,
    required this.diffAdd,
    required this.diffAddStrong,
    required this.diffDel,
    required this.diffDelStrong,
    required this.recess,
    required this.synKw,
    required this.synStr,
    required this.synCom,
    required this.synNum,
    required this.data1,
    required this.data2,
    required this.data3,
    required this.onData,
    required this.tagText,
    required this.tag0,
    required this.tag1,
    required this.tag2,
    required this.tag3,
    required this.tag4,
    required this.tag5,
    required this.tag6,
    required this.tag7,
    required this.tag8,
    required this.tag9,
    required this.noteYellow,
    required this.notePink,
    required this.noteBlue,
    required this.noteGreen,
    required this.notePurple,
    required this.scrim,
    required this.shadow,
    required this.glass,
    required this.glassOpaque,
    required this.glassSaturation,
    required this.glassComposer,
    required this.glassComposerBlur,
    required this.glassComposerSaturation,
    required this.glassRim,
    required this.glassSpec,
    required this.rimTide,
    required this.rimPerson,
    required this.pool,
    required this.raised,
    required this.glassHighlight,
    required this.glassHighlightRim,
    required this.rimChip,
    required this.textPlaceholder,
    required this.textDisabled,
    required this.iconKnock,
  });

  final Color chrome;
  final Color card;
  final Color subtle;
  final Color surface;
  final Color hover;
  final Color hoverCard;
  final Color field;
  final Color selected;
  final Color border;
  final Color borderStrong;
  final Color text;
  final Color textMuted;
  final Color textFaint;
  final Color accent;
  final Color onAccent;
  final Color accentSubtle;
  final Color person;
  final Color tide;
  final Color tideUnder;
  final Color seam;
  final Color seamGlow;
  final Color seamTip;
  final Color focus;
  final Color key;
  final Color onKey;
  final Color success;
  final Color successSubtle;
  final Color warning;
  final Color warningSubtle;
  final Color warningBorder;
  final Color danger;
  final Color dangerSubtle;
  final Color diffAdd;
  final Color diffAddStrong;
  final Color diffDel;
  final Color diffDelStrong;
  final Color recess;
  final Color synKw;
  final Color synStr;
  final Color synCom;
  final Color synNum;
  final Color data1;
  final Color data2;
  final Color data3;
  final Color onData;
  final Color tagText;
  final Color tag0;
  final Color tag1;
  final Color tag2;
  final Color tag3;
  final Color tag4;
  final Color tag5;
  final Color tag6;
  final Color tag7;
  final Color tag8;
  final Color tag9;
  final Color noteYellow;
  final Color notePink;
  final Color noteBlue;
  final Color noteGreen;
  final Color notePurple;
  final Color scrim;
  final List<BoxShadow> shadow;
  final Color glass;
  final Color glassOpaque;
  final double glassSaturation;
  final Color glassComposer;
  final double glassComposerBlur;
  final double glassComposerSaturation;
  final Color glassRim;
  final Color glassSpec;
  final Color rimTide;
  final Color rimPerson;
  final Color pool;
  final Color raised;
  final Color glassHighlight;
  final Color glassHighlightRim;
  final Color rimChip;
  final Color textPlaceholder;
  final Color textDisabled;
  final Color iconKnock;

  static const light = WsPalette(
    chrome: Color(0xFFEAE5DA),
    card: Color(0xFFFEFAF0),
    subtle: Color(0xFFF7F7F5),
    surface: Color(0xFFFFFFFF),
    hover: Color(0xFFD0C9BB),
    hoverCard: Color(0xFFEFE8DA),
    field: Color(0xFFDED8CC),
    selected: Color(0xFFDFEDFC),
    border: Color(0xFFE6DFD1),
    borderStrong: Color(0xFF777268),
    text: Color(0xFF1D2026),
    textMuted: Color(0xFF444950),
    textFaint: Color(0xFF51555C),
    accent: Color(0xFF0052AD),
    onAccent: Color(0xFFFFFFFF),
    accentSubtle: Color(0xFFE5F0FD),
    person: Color(0xFF065C6A),
    tide: Color(0xFF5A35C4),
    tideUnder: Color(0x1A5A35C4),
    seam: Color(0xBF5A35C4),
    seamGlow: Color(0x735A35C4),
    seamTip: Color(0xFFA78BFF),
    focus: Color(0xFF1D2026),
    key: Color(0xFF1D2026),
    onKey: Color(0xFFFEFAF0),
    success: Color(0xFF2F5E44),
    successSubtle: Color(0xFFEDF3EC),
    warning: Color(0xFF854400),
    warningSubtle: Color(0xFFFBECDD),
    warningBorder: Color(0xFFF2C9A0),
    danger: Color(0xFF86201E),
    dangerSubtle: Color(0xFFFDEBEC),
    diffAdd: Color(0xFFE6FFEC),
    diffAddStrong: Color(0xFFCCFFD8),
    diffDel: Color(0xFFFFEBE9),
    diffDelStrong: Color(0xFFFFD7D5),
    recess: Color(0xFFF2ECDF),
    synKw: Color(0xFFCF222E),
    synStr: Color(0xFF0A3069),
    synCom: Color(0xFF5F6873),
    synNum: Color(0xFF0550AE),
    data1: Color(0xFF0064D2),
    data2: Color(0xFF3D7A58),
    data3: Color(0xFF8A5FAD),
    onData: Color(0xFFFFFFFF),
    tagText: Color(0xFF32302C),
    tag0: Color(0x80E3E2E0),
    tag1: Color(0xFFE3E2E0),
    tag2: Color(0xFFEEE0DA),
    tag3: Color(0xFFFADEC9),
    tag4: Color(0xFFFDECC8),
    tag5: Color(0xFFDBEDDB),
    tag6: Color(0xFFD3E5EF),
    tag7: Color(0xFFE8DEEE),
    tag8: Color(0xFFF5E0E9),
    tag9: Color(0xFFFFE2DD),
    noteYellow: Color(0xFFFFF1A8),
    notePink: Color(0xFFFFD6E7),
    noteBlue: Color(0xFFCFE6FF),
    noteGreen: Color(0xFFD4F2D2),
    notePurple: Color(0xFFE6D6FF),
    scrim: Color(0x2E000000),
    shadow: [
      BoxShadow(
        offset: Offset(0, 10),
        blurRadius: 30,
        spreadRadius: 0,
        color: Color(0x241C2028),
      ),
      BoxShadow(
        offset: Offset(0, 1),
        blurRadius: 3,
        spreadRadius: 0,
        color: Color(0x141C2028),
      ),
    ],
    glass: Color(0x99FEFAF0),
    glassOpaque: Color(0xFFF8F2E7),
    glassSaturation: 1.8,
    glassComposer: Color(0xCCFEFAF0),
    glassComposerBlur: 12,
    glassComposerSaturation: 1.14,
    glassRim: Color(0x1A141820),
    glassSpec: Color(0xF2FFFFFF),
    rimTide: Color(0x665A35C4),
    rimPerson: Color(0x66065C6A),
    pool: Color(0xBFFEFAF0),
    raised: Color(0xFFF2ECDF),
    glassHighlight: Color(0x0F141820),
    glassHighlightRim: Color(0x1F141820),
    rimChip: Color(0x2E141820),
    textPlaceholder: Color(0xFF2A2E34),
    textDisabled: Color(0xFFA3A7AD),
    iconKnock: Color(0xFFF9F5EB),
  );

  static const dark = WsPalette(
    chrome: Color(0xFF0E1013),
    card: Color(0xFF1E2126),
    subtle: Color(0xFF22252B),
    surface: Color(0xFF262A30),
    hover: Color(0xFF2D3138),
    hoverCard: Color(0xFF2A2E34),
    field: Color(0xFF1F2227),
    selected: Color(0xFF1B3556),
    border: Color(0xFF2D3138),
    borderStrong: Color(0xFF6B717B),
    text: Color(0xFFE6E8EB),
    textMuted: Color(0xFFB3B8C0),
    textFaint: Color(0xFF979DA5),
    accent: Color(0xFF3D9BFF),
    onAccent: Color(0xFF0B1626),
    accentSubtle: Color(0xFF182C44),
    person: Color(0xFF67D5EA),
    tide: Color(0xFFB6A1FB),
    tideUnder: Color(0x29B6A1FB),
    seam: Color(0xBFB6A1FB),
    seamGlow: Color(0x73B6A1FB),
    seamTip: Color(0xFFF3EFFF),
    focus: Color(0xFFE6E8EB),
    key: Color(0xFFE6E8EB),
    onKey: Color(0xFF16181C),
    success: Color(0xFF4DAB9A),
    successSubtle: Color(0xFF1C302B),
    warning: Color(0xFFFFA344),
    warningSubtle: Color(0xFF3A2A17),
    warningBorder: Color(0xFF6A4A22),
    danger: Color(0xFFFFB6AE),
    dangerSubtle: Color(0xFF3F2523),
    diffAdd: Color(0xFF1A2E22),
    diffAddStrong: Color(0xFF23472F),
    diffDel: Color(0xFF3A1F1F),
    diffDelStrong: Color(0xFF5C2B2B),
    recess: Color(0xFF15171B),
    synKw: Color(0xFFFF7B72),
    synStr: Color(0xFFA5D6FF),
    synCom: Color(0xFF8B949E),
    synNum: Color(0xFF79C0FF),
    data1: Color(0xFF3D9BFF),
    data2: Color(0xFF4DAB9A),
    data3: Color(0xFFB48CE6),
    onData: Color(0xFF191919),
    tagText: Color(0xCFFFFFFF),
    tag0: Color(0xFF373737),
    tag1: Color(0xFF5A5A5A),
    tag2: Color(0xFF603B2C),
    tag3: Color(0xFF854C1D),
    tag4: Color(0xFF7D5A26),
    tag5: Color(0xFF2B593F),
    tag6: Color(0xFF28456C),
    tag7: Color(0xFF492F64),
    tag8: Color(0xFF69314C),
    tag9: Color(0xFF6E3630),
    noteYellow: Color(0xFF5C5226),
    notePink: Color(0xFF5C3349),
    noteBlue: Color(0xFF2B4766),
    noteGreen: Color(0xFF2F5236),
    notePurple: Color(0xFF45305C),
    scrim: Color(0x2E000000),
    shadow: [
      BoxShadow(
        offset: Offset(0, 12),
        blurRadius: 32,
        spreadRadius: 0,
        color: Color(0x6B000000),
      ),
    ],
    glass: Color(0xB3101318),
    glassOpaque: Color(0xFF2A2D33),
    glassSaturation: 1.5,
    glassComposer: Color(0xCC282C33),
    glassComposerBlur: 16,
    glassComposerSaturation: 1.08,
    glassRim: Color(0x29FFFFFF),
    glassSpec: Color(0x1AFFFFFF),
    rimTide: Color(0x75B6A1FB),
    rimPerson: Color(0x7567D5EA),
    pool: Color(0x0DFFFFFF),
    raised: Color(0xFF282C33),
    glassHighlight: Color(0x14FFFFFF),
    glassHighlightRim: Color(0x24FFFFFF),
    rimChip: Color(0x33FFFFFF),
    textPlaceholder: Color(0xFFD3D6DB),
    textDisabled: Color(0xFF5D636C),
    iconKnock: Color(0xFF1A1C1F),
  );

  WsPalette copyWith({
    Color? border,
    Color? borderStrong,
    Color? text,
    Color? textMuted,
    Color? textFaint,
    Color? textPlaceholder,
    Color? textDisabled,
  }) => WsPalette(
    chrome: chrome,
    card: card,
    subtle: subtle,
    surface: surface,
    hover: hover,
    hoverCard: hoverCard,
    field: field,
    selected: selected,
    border: border ?? this.border,
    borderStrong: borderStrong ?? this.borderStrong,
    text: text ?? this.text,
    textMuted: textMuted ?? this.textMuted,
    textFaint: textFaint ?? this.textFaint,
    accent: accent,
    onAccent: onAccent,
    accentSubtle: accentSubtle,
    person: person,
    tide: tide,
    tideUnder: tideUnder,
    seam: seam,
    seamGlow: seamGlow,
    seamTip: seamTip,
    focus: focus,
    key: key,
    onKey: onKey,
    success: success,
    successSubtle: successSubtle,
    warning: warning,
    warningSubtle: warningSubtle,
    warningBorder: warningBorder,
    danger: danger,
    dangerSubtle: dangerSubtle,
    diffAdd: diffAdd,
    diffAddStrong: diffAddStrong,
    diffDel: diffDel,
    diffDelStrong: diffDelStrong,
    recess: recess,
    synKw: synKw,
    synStr: synStr,
    synCom: synCom,
    synNum: synNum,
    data1: data1,
    data2: data2,
    data3: data3,
    onData: onData,
    tagText: tagText,
    tag0: tag0,
    tag1: tag1,
    tag2: tag2,
    tag3: tag3,
    tag4: tag4,
    tag5: tag5,
    tag6: tag6,
    tag7: tag7,
    tag8: tag8,
    tag9: tag9,
    noteYellow: noteYellow,
    notePink: notePink,
    noteBlue: noteBlue,
    noteGreen: noteGreen,
    notePurple: notePurple,
    scrim: scrim,
    shadow: shadow,
    glass: glass,
    glassOpaque: glassOpaque,
    glassSaturation: glassSaturation,
    glassComposer: glassComposer,
    glassComposerBlur: glassComposerBlur,
    glassComposerSaturation: glassComposerSaturation,
    glassRim: glassRim,
    glassSpec: glassSpec,
    rimTide: rimTide,
    rimPerson: rimPerson,
    pool: pool,
    raised: raised,
    glassHighlight: glassHighlight,
    glassHighlightRim: glassHighlightRim,
    rimChip: rimChip,
    textPlaceholder: textPlaceholder ?? this.textPlaceholder,
    textDisabled: textDisabled ?? this.textDisabled,
    iconKnock: iconKnock,
  );
}
