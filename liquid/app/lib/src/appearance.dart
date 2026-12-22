import 'package:flutter/material.dart';

import 'agent/session_card_rows.dart';
import 'agent/session_card_settings.dart';
import 'controls.dart';
import 'format.dart';
import 'menu.dart';
import 'settings_file.dart';
import 'theme/look.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';

enum ThemeChoice {
  system(ThemeMode.system),
  light(ThemeMode.light),
  dark(ThemeMode.dark);

  const ThemeChoice(this.mode);

  final ThemeMode mode;
}

enum TextSize {
  compact(13 / 14),
  standard(1),
  large(16 / 14);

  const TextSize(this.scale);

  final double scale;
}

enum TimeFormat { system, hour12, hour24 }

const timeFormatTitle = 'Time format';
const timeFormatNote = 'System default follows your OS clock preference.';
const usageConsumedTitle = 'Show usage consumed';
const usageConsumedNote =
    'Fill usage limit bars from 0% to 100% used instead of draining the '
    'remaining allowance.';

@immutable
class Appearance {
  const Appearance({
    this.theme = ThemeChoice.system,
    this.textSize = TextSize.standard,
    this.look = const Look(),
    this.timeFormat = TimeFormat.system,
    this.showUsageConsumed = false,
  });

  factory Appearance.fromJson(Map<String, Object?> json) => Appearance(
    theme: ThemeChoice.values.asNameMap()[json['theme']] ?? ThemeChoice.system,
    textSize:
        TextSize.values.asNameMap()[json['textSize']] ?? TextSize.standard,
    look: Look.fromJson(json['look']),
    timeFormat:
        TimeFormat.values.asNameMap()[json['timeFormat']] ?? TimeFormat.system,
    showUsageConsumed: json['showUsageConsumed'] == true,
  );

  final ThemeChoice theme;
  final TextSize textSize;
  final Look look;
  final TimeFormat timeFormat;
  final bool showUsageConsumed;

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

class AppearanceController extends SavedSettings<Appearance> {
  AppearanceController([
    Appearance value = const Appearance(),
    SettingsFile? file,
  ]) : super(
         value,
         file == null ? null : (appearance) => file.save(appearance.toJson()),
         'the appearance',
       );

  static Future<AppearanceController> load(SettingsFile file) async {
    final json = await file.load();
    return AppearanceController(
      json == null ? const Appearance() : Appearance.fromJson(json),
      file,
    );
  }
}

class DisplayFormats extends StatefulWidget {
  const DisplayFormats({
    super.key,
    required this.appearance,
    required this.child,
  });

  final Appearance appearance;
  final Widget child;

  @override
  State<DisplayFormats> createState() => _DisplayFormatsState();
}

class _DisplayFormatsState extends State<DisplayFormats> {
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
        TimeFormat.system => MediaQuery.alwaysUse24HourFormatOf(context),
        TimeFormat.hour12 => false,
        TimeFormat.hour24 => true,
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

class UiScale extends StatelessWidget {
  const UiScale({super.key, required this.scale, required this.child});

  final double scale;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (scale == 1) return child;
    return LayoutBuilder(
      builder: (context, constraints) {
        final size = Size(
          constraints.maxWidth / scale,
          constraints.maxHeight / scale,
        );
        final media = MediaQuery.of(context);
        return FittedBox(
          fit: BoxFit.fill,
          alignment: Alignment.topLeft,
          child: SizedBox.fromSize(
            size: size,
            child: MediaQuery(
              data: media.copyWith(
                size: size,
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

class AppearancePane extends StatelessWidget {
  const AppearancePane({
    super.key,
    required this.appearance,
    this.cardSettings,
    this.lookRows,
  });

  final AppearanceController appearance;

  final SessionCardSettingsController? cardSettings;

  final Widget Function(Look look, ValueChanged<Look> onChanged)? lookRows;

  void _change(Appearance Function(Appearance appearance) change) =>
      appearance.change(change(appearance.value));

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final label = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact);
    Widget row(String title, Widget control, {String? note}) => Padding(
      padding: const EdgeInsets.only(bottom: WsMetrics.space4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              SizedBox(width: 120, child: Text(title, style: label)),
              control,
            ],
          ),
          if (note case final text?)
            Padding(
              padding: const EdgeInsets.only(left: 120, top: WsMetrics.space2),
              child: Text(
                text,
                style: TextStyle(
                  color: ws.textFaint,
                  fontSize: WsMetrics.fsSmall,
                ),
              ),
            ),
        ],
      ),
    );
    return ValueListenableBuilder(
      valueListenable: appearance,
      builder: (context, chosen, _) => SingleChildScrollView(
        padding: const EdgeInsets.fromLTRB(
          WsMetrics.space6,
          WsMetrics.space5,
          WsMetrics.space6,
          WsMetrics.space5,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              'Appearance',
              style: Theme.of(context).textTheme.titleMedium
                  ?.copyWith(fontWeight: WsMetrics.fwSemibold),
            ),
            const SizedBox(height: WsMetrics.space5),
            row(
              'Theme',
              Segments(
                options: const [
                  (ThemeChoice.system, 'System'),
                  (ThemeChoice.light, 'Light'),
                  (ThemeChoice.dark, 'Dark'),
                ],
                selected: chosen.theme,
                onSelect: (theme) => _change((it) => it.copyWith(theme: theme)),
              ),
            ),
            row(
              'Text size',
              Segments(
                options: const [
                  (TextSize.compact, 'Compact'),
                  (TextSize.standard, 'Default'),
                  (TextSize.large, 'Large'),
                ],
                selected: chosen.textSize,
                onSelect: (size) =>
                    _change((it) => it.copyWith(textSize: size)),
              ),
            ),
            row(
              timeFormatTitle,
              Segments(
                options: const [
                  (TimeFormat.system, 'System default'),
                  (TimeFormat.hour12, '12-hour'),
                  (TimeFormat.hour24, '24-hour'),
                ],
                selected: chosen.timeFormat,
                onSelect: (format) =>
                    _change((it) => it.copyWith(timeFormat: format)),
              ),
              note: timeFormatNote,
            ),
            row(
              usageConsumedTitle,
              Switch(
                value: chosen.showUsageConsumed,
                activeTrackColor: ws.accent,
                onChanged: (on) =>
                    _change((it) => it.copyWith(showUsageConsumed: on)),
              ),
              note: usageConsumedNote,
            ),
            if (cardSettings case final cards?)
              row(
                'Thread details',
                _ThreadDetailsMenu(settings: cards),
                note: 'Choose what the thread details card shows. You can also right-click the card.',
              ),
            ?lookRows?.call(
              chosen.look,
              (look) => _change((it) => it.copyWith(look: look)),
            ),
          ],
        ),
      ),
    );
  }
}

class _ThreadDetailsMenu extends StatefulWidget {
  const _ThreadDetailsMenu({required this.settings});

  final SessionCardSettingsController settings;

  @override
  State<_ThreadDetailsMenu> createState() => _ThreadDetailsMenuState();
}

class _ThreadDetailsMenuState extends State<_ThreadDetailsMenu> {
  final _button = FocusNode(debugLabel: 'thread details');

  @override
  void dispose() {
    _button.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.settings,
    builder: (context, _) {
      final shown = CardItem.values.where(widget.settings.value.shows).length;
      final count = '$shown of ${CardItem.values.length} on';
      return MenuButton<bool>(
        listenable: widget.settings,
        entries: (choose) => threadDetailsEntries(widget.settings, choose),
        trigger: (open) => SecondaryButton(
          label: count,
          semanticsLabel: 'Thread details: $count',
          focusNode: _button,
          onPressed: open,
        ),
      );
    },
  );
}
