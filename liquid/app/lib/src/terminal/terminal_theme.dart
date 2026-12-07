import 'package:flterm/flterm.dart' show ColorPalette, TerminalTheme;

import '../theme/tokens.g.dart';

/// The terminal's colors and font from Liquid's tokens, so it follows light, dark and system.
TerminalTheme liquidTerminalTheme(WsPalette ws) => TerminalTheme(
  palette: ColorPalette(
    ansiColors: [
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
    ],
    background: ws.canvas,
    foreground: ws.text,
  ),
  fontFamily: WsMetrics.fontMono.first,
  fontFamilyFallback: WsMetrics.fontMono.skip(1).toList(),
  fontSize: WsMetrics.fsMono,
);
