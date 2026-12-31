import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../choice_rows.dart';
import '../controls.dart';
import '../setting_text.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';
import 'number_field.dart';
import 'setting_menu.dart';

typedef HeldSettings<S, P> = ({
  S now,
  S standard,
  Future<bool> Function(P) save,
});

class const Setting<S, P>(
  final SettingText text,
  final Widget Function(SettingText text, HeldSettings<S, P> held) row, {
  final bool Function(S now)? shown,
}) {
  static Setting<S, P> of<S, P, V>(
    String title,
    String description, {
    required V Function(S now) read,
    required P Function(S now, V value) write,
    required Widget Function(S now, V value, Future<bool> Function(V) save)
    control,
    Widget? Function(S now, Future<bool> Function(P) save)? below,
    String? Function(S now)? says,
    String? Function(S now)? fixed,
    bool wide = false,
    Key? key,
    bool Function(S now)? shown,
  }) => Setting(SettingText(title, description), shown: shown, (text, held) {
    final (:now, :standard, save: change) = held;
    Future<bool> save(V value) => change(write(now, value));
    final value = read(now);
    final usual = read(standard);
    final refused = fixed?.call(now);
    final changed = refused == null && !_same(value, usual);
    final shown = refused == null
        ? control(now, value, save)
        : _Fixed(refused, key: key);
    final more = below?.call(now, change);
    return SettingRow(
      title: text.title,
      description: says?.call(now) ?? text.description,
      reset: changed
          ? SettingResetIcon(
              label: text.resetLabel,
              onPressed: () => save(usual),
            )
          : null,
      control: wide ? null : shown,
      below: wide && more != null
          ? Column(
              crossAxisAlignment: .start,
              spacing: WsMetrics.space3,
              children: [shown, more],
            )
          : more ?? (wide ? shown : null),
    );
  });

  static Setting<S, P> toggle<S, P>(
    String title,
    String description, {
    Key? key,
    required bool Function(S now) read,
    required P Function(S now, bool on) write,
    String? Function(S now)? fixed,
    bool Function(S now)? shown,
  }) => of(
    title,
    description,
    key: key,
    read: read,
    write: write,
    fixed: fixed,
    shown: shown,
    control: (_, on, save) =>
        SettingSwitch(key: key, value: on, onChanged: save),
  );

  static Setting<S, P> choice<S, P, V>(
    String title,
    String description, {
    required List<(V, String)> options,
    required V Function(S now) read,
    required P Function(S now, V value) write,
    Widget? Function(S now, Future<bool> Function(P) save)? below,
    String? Function(S now)? says,
    String? Function(S now)? fixed,
    bool wide = true,
  }) => of(
    title,
    description,
    read: read,
    write: write,
    below: below,
    says: says,
    fixed: fixed,
    wide: wide,
    control: (_, value, save) => Segments<V>(
      dense: true,
      options: options,
      selected: value,
      onSelect: save,
    ),
  );

  static Setting<S, P> menu<S, P, V>(
    String title,
    String description, {
    required List<(V, String)> options,
    required V Function(S now) read,
    required P Function(S now, V value) write,
  }) => of(
    title,
    description,
    read: read,
    write: write,
    control: (_, value, save) => SettingMenu(
      key: Key(title),
      title: title,
      shown: options.firstWhere((option) => option.$1 == value).$2,
      entries: (choose) =>
          choiceRows(options, value, (value) => choose(() => save(value))),
    ),
  );

  static Setting<S, P> words<S, P>(
    String title,
    String description, {
    required Key key,
    required String Function(S now) read,
    required P Function(S now, String words) write,
    required String hint,
    int lines = 1,
    bool Function(S now)? shown,
  }) => of(
    title,
    description,
    read: read,
    write: write,
    wide: lines > 1,
    shown: shown,
    control: (_, words, save) => SizedBox(
      width: lines > 1 ? null : 240,
      child: CommitTextField(
        key: key,
        value: words,
        hint: hint,
        minLines: lines,
        maxLines: lines,
        onCommit: save,
      ),
    ),
  );

  static Setting<S, P> number<S, P>(
    String title,
    String description, {
    required Key key,
    required int Function(S now) read,
    required P Function(S now, int value) write,
    int min = 0,
    required int max,
    bool Function(S now)? shown,
  }) => of(
    title,
    description,
    read: read,
    write: write,
    shown: shown,
    control: (_, value, save) =>
        NumberField(key: key, value: value, min: min, max: max, onCommit: save),
  );
}

bool _same(Object? value, Object? standard) => switch ((value, standard)) {
  (final List<Object?> value, final List<Object?> standard) => setEquals(
    value.toSet(),
    standard.toSet(),
  ),
  _ => value == standard,
};

class const _Fixed(final String text, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      Text(text, style: TextStyle(color: context.ws.textMuted));
}

class const SettingGroup<S, P>(
  final String title,
  final List<Setting<S, P>> settings, {
  final bool folded = false,
  final Widget? Function(S now)? note,
}) {
  List<Widget> rows(HeldSettings<S, P> held) {
    final now = held.now;
    final rows = [
      for (final setting in settings)
        if (setting.shown?.call(now) ?? true) setting.row(setting.text, held),
    ];
    if (rows.isEmpty) return const [];
    if (folded) {
      return [
        SettingsFold(
          title: title,
          finds: [for (final setting in settings) setting.text],
          children: rows,
        ),
      ];
    }
    return [
      if (title.isNotEmpty) SettingsSectionTitle(title),
      ?note?.call(now),
      ...rows,
    ];
  }
}

extension SettingGroups<S, P> on List<SettingGroup<S, P>> {
  List<SettingText> get texts => [
    for (final group in this)
      for (final setting in group.settings) setting.text,
  ];

  Widget column(S now, S standard, Future<bool> Function(P) save) {
    final held = (now: now, standard: standard, save: save);
    return Column(
      crossAxisAlignment: .stretch,
      children: [for (final group in this) ...group.rows(held)],
    );
  }
}
