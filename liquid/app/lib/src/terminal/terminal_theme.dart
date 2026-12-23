import 'dart:ui' show Color;

import 'package:flterm/flterm.dart' show ColorPalette, TerminalTheme;

import '../theme/look.dart';
import '../theme/tokens.g.dart';

List<Color> ansiColors(WsPalette ws) => [
  ws.text,
  ws.danger,
  ws.success,
  ws.warning,
  ws.accent,
  ws.data3,
  ws.data1,
  ws.textMuted,
  ws.textFaint,
  ws.danger,
  ws.success,
  ws.warning,
  ws.accent,
  ws.data3,
  ws.data1,
  ws.text,
];

TerminalTheme liquidTerminalTheme(WsPalette ws, Look look) => TerminalTheme(
  palette: ColorPalette(
    ansiColors: ansiColors(ws),
    background: ws.card,
    foreground: ws.text,
  ),
  fontFamily: look.terminalFonts.first,
  fontFamilyFallback: look.terminalFonts,
  fontSize: look.used(LookFont.terminal).size,
);
