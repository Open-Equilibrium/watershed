import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'format.dart';
import 'settings_file.dart';
import 'theme/look.dart';

enum ThemeChoice(final ThemeMode mode) {
  system(.system),
  light(.light),
  dark(.dark),
}

enum TextSize(final double scale) {
  compact(13 / 14),
  standard(1),
  large(16 / 14),
}

enum TimeFormat() {
  system,
  hour12,
  hour24,
}

@immutable
class const Appearance({
  final ThemeChoice theme = .system,
  final TextSize textSize = .standard,
  final Look look = const Look(),
  final TimeFormat timeFormat = .system,
  final bool showUsageConsumed = false,
}) {
  factory Appearance.fromJson(Map<String, Object?> json) => Appearance(
    theme: .values.asNameMap()[json['theme']] ?? .system,
    textSize: .values.asNameMap()[json['textSize']] ?? .standard,
    look: .fromJson(json['look']),
    timeFormat: .values.asNameMap()[json['timeFormat']] ?? .system,
    showUsageConsumed: json['showUsageConsumed'] == true,
  );

  Appearance copyWith({
    ThemeChoice? theme,
    TextSize? textSize,
    TimeFormat? timeFormat,
    bool? showUsageConsumed,
    Look? look,
  }) => Appearance(
    theme: theme ?? this.theme,
    textSize: textSize ?? this.textSize,
    timeFormat: timeFormat ?? this.timeFormat,
    showUsageConsumed: showUsageConsumed ?? this.showUsageConsumed,
    look: look ?? this.look,
  );

  Map<String, Object?> toJson() => {
    'theme': theme.name,
    'textSize': textSize.name,
    'look': look.toJson(),
    'timeFormat': timeFormat.name,
    'showUsageConsumed': showUsageConsumed,
  };
}

class AppearanceController([
  Appearance value = const Appearance(),
  SettingsFile? file,
]) extends SavedSettings<Appearance> {
  this
    : super.inFile(
        value,
        file,
        (appearance) => appearance.toJson(),
        'the appearance',
      );

  static Future<AppearanceController> load(SettingsFile file) async =>
      AppearanceController(await file.read(Appearance.fromJson), file);
}

class const DisplayFormats({
  super.key,
  required final Appearance appearance,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<DisplayFormats> createState() => _DisplayFormatsState();
}

class _DisplayFormatsState() extends State<DisplayFormats> {
  (bool, bool)? _applied;

  void _redraw() {
    if (!mounted) return;
    void mark(Element element) {
      element.markNeedsBuild();
      element.visitChildren(mark);
    }

    context.visitChildElements(mark);
  }

  @override
  Widget build(BuildContext context) {
    final next = (
      switch (widget.appearance.timeFormat) {
        .system => MediaQuery.alwaysUse24HourFormatOf(context),
        .hour12 => false,
        .hour24 => true,
      },
      widget.appearance.showUsageConsumed,
    );
    if (next != _applied) {
      if (_applied != null) {
        WidgetsBinding.instance.addPostFrameCallback((_) => _redraw());
      }
      _applied = next;
      clockIs24Hour = next.$1;
      usageShownAsUsed = next.$2;
    }
    return widget.child;
  }
}

class const UiScale({
  super.key,
  required final double scale,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final linux = defaultTargetPlatform == TargetPlatform.linux;
    final system = linux ? MediaQuery.textScalerOf(context).scale(1) : 1.0;
    if (!linux && scale == 1) return child;
    return LayoutBuilder(
      builder: (context, constraints) {
        final room = min(
          constraints.maxWidth / 400,
          constraints.maxHeight / 360,
        );
        final scale = min(this.scale * system, max(this.scale, room));
        final size = Size(
          constraints.maxWidth / scale,
          constraints.maxHeight / scale,
        );
        final media = MediaQuery.of(context);
        return FittedBox(
          fit: .fill,
          alignment: .topLeft,
          child: SizedBox.fromSize(
            size: size,
            child: MediaQuery(
              data: media.copyWith(
                size: size,
                textScaler: linux ? TextScaler.noScaling : media.textScaler,
                padding: media.padding / scale,
                viewPadding: media.viewPadding / scale,
                viewInsets: media.viewInsets / scale,
                systemGestureInsets: media.systemGestureInsets / scale,
              ),
              child: child,
            ),
          ),
        );
      },
    );
  }
}
