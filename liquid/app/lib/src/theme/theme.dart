import 'package:flutter/material.dart';

import 'look.dart';
import 'tokens.g.dart';

@immutable
class const WsTheme(final WsPalette palette, [final Look look = const Look()])
    extends ThemeExtension<WsTheme> {
  @override
  WsTheme copyWith({WsPalette? palette, Look? look}) =>
      WsTheme(palette ?? this.palette, look ?? this.look);

  @override
  WsTheme lerp(WsTheme? other, double t) => t < 0.5 ? this : (other ?? this);
}

extension WsThemeContext on BuildContext {
  WsPalette get ws => Theme.of(this).extension<WsTheme>()!.palette;

  Look get look => Theme.of(this).extension<WsTheme>()!.look;
}

ThemeData liquidTheme(Brightness brightness, [Look chosen = const Look()]) {
  final look = chosen.drawn;
  final dark = brightness == .dark;
  final palette = look.contrasted(dark ? .dark : .light, dark: dark);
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
    fontFamily: look.interfaceFont.isEmpty ? null : look.interfaceFont,
    scaffoldBackgroundColor: palette.card,
    colorScheme: .fromSeed(
      seedColor: palette.accent,
      brightness: brightness,
      primary: palette.accent,
      onPrimary: palette.onAccent,
      surface: palette.card,
      onSurface: palette.text,
      error: palette.danger,
    ),
    dividerColor: palette.border,
    hoverColor: palette.hover,
    focusColor: palette.hover,
    highlightColor: palette.hover,
    splashFactory: NoSplash.splashFactory,
    inputDecorationTheme: InputDecorationThemeData(
      hintStyle: TextStyle(color: palette.textFaint),
    ),
    tooltipTheme: TooltipThemeData(
      waitDuration: WsMetrics.tooltipWait,
      constraints: const BoxConstraints(minHeight: WsMetrics.sizeButton),
      padding: const .symmetric(horizontal: WsMetrics.space3),
      decoration: BoxDecoration(
        color: palette.glassOpaque,
        border: .all(color: palette.glassRim),
        borderRadius: .circular(WsMetrics.radius),
        boxShadow: palette.shadow,
      ),
      textStyle: style(
        WsMetrics.fsSmall,
        WsMetrics.lhSmallDense,
        WsMetrics.fwRegular,
        palette.text,
      ),
    ),
    dialogTheme: DialogThemeData(
      shape: RoundedRectangleBorder(borderRadius: .circular(WsMetrics.radius)),
    ),
    checkboxTheme: CheckboxThemeData(
      side: BorderSide(color: palette.borderStrong),
      shape: RoundedRectangleBorder(borderRadius: .circular(WsMetrics.radius)),
      fillColor: WidgetStateProperty.resolveWith(
        (states) => states.contains(WidgetState.selected)
            ? palette.accent
            : Colors.transparent,
      ),
      checkColor: WidgetStatePropertyAll(palette.onAccent),
      materialTapTargetSize: .shrinkWrap,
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
      materialTapTargetSize: .shrinkWrap,
    ),
    textTheme: TextTheme(
      displaySmall: headingStyle(
        WsMetrics.fsTitle,
        WsMetrics.lhTitle,
        palette.text,
      ),
      headlineSmall: headingStyle(WsMetrics.fsH1, WsMetrics.lhH1, palette.text),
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
    extensions: [WsTheme(palette, look)],
  );
}

TextStyle headingStyle(double size, double lineHeight, Color color) {
  final adjusted = size * WsMetrics.headingAdjust;
  return TextStyle(
    fontFamily: WsMetrics.fontHeading.first,
    fontFamilyFallback: WsMetrics.fontHeading,
    fontSize: adjusted,
    height: lineHeight / adjusted,
    fontWeight: WsMetrics.fwBold,
    color: color,
  );
}

BoxDecoration roundedBox(Color? fill, {Color? border, double width = 1}) =>
    BoxDecoration(
      color: fill,
      borderRadius: .circular(WsMetrics.radius),
      border: border == null ? null : .all(color: border, width: width),
    );

BoxDecoration ruledBox(WsPalette ws, [Color? fill]) => BoxDecoration(
  color: fill,
  border: Border(bottom: BorderSide(color: ws.border)),
);

TextStyle smallStyle(Color color, [FontWeight? weight]) =>
    TextStyle(fontSize: WsMetrics.fsSmall, fontWeight: weight, color: color);

TextStyle captionStyle(
  Color color, {
  double line = WsMetrics.lhSmall,
  FontWeight? weight,
}) => smallStyle(color, weight).copyWith(height: line / WsMetrics.fsSmall);

TextStyle compactStyle(Color color, [FontWeight? weight]) =>
    TextStyle(fontSize: WsMetrics.fsCompact, fontWeight: weight, color: color);

TextStyle uiStyle(Color color, [FontWeight? weight]) =>
    TextStyle(fontSize: WsMetrics.fsUi, fontWeight: weight, color: color);

TextStyle monoStyle(BuildContext context, {Color? color}) {
  final fonts = context.look.codeFonts;
  return TextStyle(
    fontFamily: fonts.first,
    fontFamilyFallback: fonts,
    fontSize: context.look.used(.code).size,
    height: WsMetrics.lhMono / WsMetrics.fsMono,
    color: color ?? context.ws.text,
  );
}

TextStyle codeStyle(BuildContext context) =>
    monoStyle(context).copyWith(height: WsMetrics.lhCode / WsMetrics.fsCode);
