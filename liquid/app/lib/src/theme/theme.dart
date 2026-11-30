import 'package:flutter/material.dart';

import 'tokens.g.dart';

@immutable
class WsTheme extends ThemeExtension<WsTheme> {
  const WsTheme(this.palette);

  final WsPalette palette;

  @override
  WsTheme copyWith({WsPalette? palette}) => WsTheme(palette ?? this.palette);

  @override
  WsTheme lerp(WsTheme? other, double t) => t < 0.5 ? this : (other ?? this);
}

extension WsThemeContext on BuildContext {
  WsPalette get ws => Theme.of(this).extension<WsTheme>()!.palette;
}

ThemeData liquidTheme(Brightness brightness) {
  final palette = brightness == Brightness.dark
      ? WsPalette.dark
      : WsPalette.light;
  TextStyle style(
    double size,
    double lineHeight,
    FontWeight weight,
    Color color,
  ) => TextStyle(
    fontSize: size,
    height: lineHeight / size,
    fontWeight: weight,
    color: color,
  );
  return ThemeData(
    brightness: brightness,
    scaffoldBackgroundColor: palette.canvas,
    colorScheme: ColorScheme.fromSeed(
      seedColor: palette.accent,
      brightness: brightness,
      primary: palette.accent,
      onPrimary: palette.onAccent,
      surface: palette.canvas,
      onSurface: palette.text,
      error: palette.danger,
    ),
    dividerColor: palette.border,
    hoverColor: palette.hover,
    focusColor: palette.hover,
    highlightColor: palette.hover,
    splashFactory: NoSplash.splashFactory,
    checkboxTheme: CheckboxThemeData(
      side: BorderSide(color: palette.borderStrong),
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
      ),
      fillColor: WidgetStateProperty.resolveWith(
        (states) => states.contains(WidgetState.selected)
            ? palette.accent
            : Colors.transparent,
      ),
      checkColor: WidgetStatePropertyAll(palette.onAccent),
      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
    ),
    switchTheme: SwitchThemeData(
      thumbColor: WidgetStateProperty.resolveWith(
        (states) => states.contains(WidgetState.selected)
            ? palette.onAccent
            : palette.textFaint,
      ),
      trackColor: WidgetStateProperty.resolveWith(
        (states) => states.contains(WidgetState.selected)
            ? palette.accent
            : palette.subtle,
      ),
      trackOutlineColor: WidgetStateProperty.resolveWith(
        (states) => states.contains(WidgetState.selected)
            ? Colors.transparent
            : palette.borderStrong,
      ),
      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
    ),
    popupMenuTheme: PopupMenuThemeData(
      color: palette.canvas,
      surfaceTintColor: Colors.transparent,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
      ),
    ),
    textTheme: TextTheme(
      displaySmall: style(
        WsMetrics.fsDisplay,
        WsMetrics.lhDisplay,
        WsMetrics.fwBold,
        palette.text,
      ),
      headlineSmall: style(
        WsMetrics.fsH1,
        WsMetrics.lhH1,
        WsMetrics.fwSemibold,
        palette.text,
      ),
      titleLarge: style(
        WsMetrics.fsH2,
        WsMetrics.lhH2,
        WsMetrics.fwSemibold,
        palette.text,
      ),
      titleMedium: style(
        WsMetrics.fsH3,
        WsMetrics.lhH3,
        WsMetrics.fwSemibold,
        palette.text,
      ),
      bodyLarge: style(
        WsMetrics.fsProse,
        WsMetrics.lhProse,
        WsMetrics.fwRegular,
        palette.text,
      ),
      bodyMedium: style(
        WsMetrics.fsUi,
        WsMetrics.lhUi,
        WsMetrics.fwRegular,
        palette.text,
      ),
      bodySmall: style(
        WsMetrics.fsSmall,
        WsMetrics.lhSmall,
        WsMetrics.fwRegular,
        palette.textMuted,
      ),
      labelMedium: style(
        WsMetrics.fsUi,
        WsMetrics.lhUi,
        WsMetrics.fwMedium,
        palette.text,
      ),
    ),
    extensions: [WsTheme(palette)],
  );
}

TextStyle monoStyle(BuildContext context, {Color? color}) => TextStyle(
  fontFamily: 'Menlo',
  fontFamilyFallback: WsMetrics.fontMono,
  fontSize: WsMetrics.fsMono,
  height: WsMetrics.lhMono / WsMetrics.fsMono,
  color: color ?? context.ws.text,
);
