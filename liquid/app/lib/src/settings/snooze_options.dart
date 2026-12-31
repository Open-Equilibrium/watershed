import 'dart:math' as math;

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/host_settings.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_setting_list.dart';
import 'host_settings_pane.dart';
import '../format.dart';

BridgeSnoozePreset _after(int minutes) =>
    BridgeSnoozePreset(kind: .after, minutes: minutes, day: .today, time: '');

BridgeSnoozePreset _at(SnoozeDay day, String time) =>
    BridgeSnoozePreset(kind: .at, minutes: 0, day: day, time: time);

const _maxPresets = 8;
const _maxMinutes = 30 * 24 * 60;
const _weekdayNames = {
  SnoozeDay.monday: 'Monday',
  SnoozeDay.tuesday: 'Tuesday',
  SnoozeDay.wednesday: 'Wednesday',
  SnoozeDay.thursday: 'Thursday',
  SnoozeDay.friday: 'Friday',
  SnoozeDay.saturday: 'Saturday',
  SnoozeDay.sunday: 'Sunday',
};
final _weekdays = _weekdayNames.keys.toList();
const _units = {1: 'minute', 60: 'hour', 1440: 'day'};

int _unitOf(int minutes) =>
    _units.keys.lastWhere((unit) => minutes % unit == 0);

class const SnoozeMenuItem({
  required final String label,
  required final String when,
  required final DateTime wake,
});

SnoozeMenuItem? resolveSnoozePreset(BridgeSnoozePreset preset, DateTime now) {
  String when(DateTime wake) => DateUtils.isSameDay(wake, now)
      ? formatClock(wake)
      : '${DateFormat.E().format(wake)} ${formatClock(wake)}';
  if (preset.kind == .after) {
    final wake = now.add(Duration(minutes: preset.minutes));
    return SnoozeMenuItem(
      label: _durationLabel(preset.minutes),
      when: when(wake),
      wake: wake,
    );
  }
  final daysAhead = switch (preset.day) {
    .today => 0,
    .tomorrow => 1,
    _ => _weekdayDaysAhead(preset.day, now),
  };
  final hour = int.parse(preset.time.substring(0, 2));
  final minute = int.parse(preset.time.substring(3));
  final wake = DateTime(now.year, now.month, now.day + daysAhead, hour, minute);
  if (!wake.isAfter(now)) return null;
  final namesDay = !(daysAhead > 1 && preset.day == .monday);
  return SnoozeMenuItem(
    label: _atLabel(preset.day, daysAhead, hour),
    when: namesDay ? formatClock(wake) : when(wake),
    wake: wake,
  );
}

final indefiniteSnoozeUntil = DateTime.utc(9999, 12, 31, 23, 59, 59);

List<SnoozeMenuItem> snoozeMenu(
  List<BridgeSnoozePreset> presets,
  DateTime now,
) {
  final items = [
    for (final preset in presets) ?resolveSnoozePreset(preset, now),
  ]..sort((a, b) => a.wake.compareTo(b.wake));
  final seen = <int>{};
  return [
    for (final item in items)
      if (seen.add(item.wake.millisecondsSinceEpoch ~/ 60000)) item,
    SnoozeMenuItem(
      label: 'Indefinitely',
      when: '',
      wake: indefiniteSnoozeUntil,
    ),
  ];
}

List<String> snoozeMenuLabels(List<BridgeSnoozePreset> presets, DateTime now) {
  final menu = snoozeMenu(presets, now);
  final repeated = {
    for (final item in menu)
      if (menu.where((other) => other.label == item.label).length > 1)
        item.label,
  };
  return [
    for (final item in menu)
      repeated.contains(item.label) ? '${item.label} ${item.when}' : item.label,
  ];
}

String snoozeWakeLabel(int untilMs, DateTime now) {
  if (untilMs >= indefiniteSnoozeUntil.millisecondsSinceEpoch) return '∞';
  final nowMs = now.millisecondsSinceEpoch;
  if (untilMs <= nowMs) return 'now';
  final minutes = math.max(1, untilMs ~/ 60000 - nowMs ~/ 60000);
  if (minutes < 60) return '${minutes}m';
  if (minutes < 24 * 60) return '${(minutes / 60).ceil()}h';
  return '${(minutes / (24 * 60)).ceil()}d';
}

List<BridgeSnoozePreset> sortSnoozePresets(
  List<BridgeSnoozePreset> presets,
  DateTime now,
) {
  final wakes = [
    for (final preset in presets)
      resolveSnoozePreset(preset, now)?.wake.millisecondsSinceEpoch,
  ];
  final order = List.generate(presets.length, (index) => index)
    ..sort((a, b) {
      final wakeA = wakes[a];
      final wakeB = wakes[b];
      if (wakeA == wakeB) return a.compareTo(b);
      if (wakeA == null) return 1;
      if (wakeB == null) return -1;
      return wakeA.compareTo(wakeB);
    });
  return [for (final index in order) presets[index]];
}

String _durationLabel(int minutes) {
  final unit = _unitOf(minutes);
  return 'In ${plural(minutes ~/ unit, _units[unit]!)}';
}

String _atLabel(SnoozeDay day, int daysAhead, int hour) {
  if (daysAhead == 0) {
    return hour < 12
        ? 'This morning'
        : hour < 17
        ? 'This afternoon'
        : 'This evening';
  }
  if (daysAhead == 1) return 'Tomorrow';
  if (day == .monday) return 'Next week';
  final name = _weekdayNames[day]!;
  return daysAhead == 7 ? 'Next $name' : name;
}

int _weekdayDaysAhead(SnoozeDay day, DateTime now) {
  final ahead = (_weekdays.indexOf(day) + 1 - now.weekday) % 7;
  return ahead == 0 ? 7 : ahead;
}

class const SnoozeOptionsEditor({
  super.key,
  required final List<BridgeSnoozePreset> presets,
  required final Future<bool> Function(List<BridgeSnoozePreset>) onSave,
}) extends StatefulWidget {
  @override
  State<SnoozeOptionsEditor> createState() => _SnoozeOptionsEditorState();
}

class _SnoozeOptionsEditorState() extends State<SnoozeOptionsEditor> {
  var _ids = 0;
  late var _rows = _numbered(widget.presets);

  List<BridgeSnoozePreset> get _presets => [for (final row in _rows) row.$2];

  List<(int, BridgeSnoozePreset)> _numbered(List<BridgeSnoozePreset> presets) =>
      [for (final preset in presets) (_ids++, preset)];

  @override
  void didUpdateWidget(SnoozeOptionsEditor old) {
    super.didUpdateWidget(old);
    if (!listEquals(old.presets, widget.presets) &&
        !listEquals(_presets, widget.presets)) {
      _rows = _numbered(widget.presets);
    }
  }

  Future<bool> _save(List<(int, BridgeSnoozePreset)> rows) async {
    final before = _rows;
    final sorted = [
      for (final preset in sortSnoozePresets([
        for (final row in rows) row.$2,
      ], .now()))
        rows.firstWhere((row) => identical(row.$2, preset)),
    ];
    _rows = sorted;
    if (mounted) setState(() {});
    final saved = await widget.onSave(_presets);
    if (!saved && identical(_rows, sorted)) _rows = before;
    if (mounted) setState(() {});
    return saved;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final now = DateTime.now();
    final menu = snoozeMenuLabels(_presets, now);
    return Column(
      crossAxisAlignment: .start,
      children: [
        for (final (index, (id, preset)) in _rows.indexed)
          Padding(
            key: ValueKey(id),
            padding: const .only(bottom: WsMetrics.space2),
            child: _SnoozeOptionRow(
              index: index,
              id: id,
              preset: preset,
              now: now,
              onChanged: (next) => _save([
                for (final row in _rows) row.$1 == id ? (id, next) : row,
              ]),
              onRemove: () => _save([
                for (final row in _rows)
                  if (row.$1 != id) row,
              ]),
            ),
          ),
        Text('Menu now: ${menu.join(' · ')}', style: smallStyle(ws.textFaint)),
        const SizedBox(height: WsMetrics.space3),
        Row(
          children: [
            if (_presets.length >= _maxPresets)
              DisabledAction(
                reason: 'Up to $_maxPresets options',
                child: GhostButton(
                  label: 'Add option',
                  icon: LucideIcons.plus,
                  onPressed: () {},
                ),
              )
            else
              GhostButton(
                key: const Key('snooze-add'),
                label: 'Add option',
                icon: LucideIcons.plus,
                onPressed: () => _save([
                  ..._rows,
                  ..._numbered([_nextCandidate(_presets)]),
                ]),
              ),
          ],
        ),
      ],
    );
  }
}

BridgeSnoozePreset _nextCandidate(List<BridgeSnoozePreset> presets) {
  final candidates = [
    ...hostSettingDefaults.snoozePresets,
    _after(30),
    _at(.saturday, '09:00'),
    _after(24 * 60),
  ];
  return candidates.firstWhere(
    (candidate) => !presets.contains(candidate),
    orElse: () => _after(60),
  );
}

class const _SnoozeOptionRow({
  required final int index,
  required final int id,
  required final BridgeSnoozePreset preset,
  required final DateTime now,
  required final Future<bool> Function(BridgeSnoozePreset) onChanged,
  required final VoidCallback onRemove,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final resolved = resolveSnoozePreset(preset, now);
    return Row(
      children: [
        _WhenMenu(preset: preset, onChanged: onChanged),
        const SizedBox(width: WsMetrics.space2),
        if (preset.kind == .after)
          _DurationFields(
            name: 'Snooze option ${index + 1}',
            preset: preset,
            onChanged: onChanged,
          )
        else ...[
          Text('at', style: smallStyle(ws.textMuted)),
          const SizedBox(width: WsMetrics.space2),
          SizedBox(
            width: 72,
            child: CommitTextField(
              key: Key('snooze-time-$id'),
              name: 'Snooze option ${index + 1}',
              value: preset.time,
              hint: 'HH:MM',
              validate: (text) =>
                  _timePattern.hasMatch(text) ? null : 'Enter a time as HH:MM',
              onCommit: (time) => onChanged(_at(preset.day, time)),
            ),
          ),
        ],
        const Spacer(),
        Flexible(
          child: Text(
            resolved == null
                ? 'Passed for today'
                : '${resolved.label} ${resolved.when}',
            overflow: .ellipsis,
            style: smallStyle(ws.textMuted),
          ),
        ),
        LiquidIconButton(
          key: Key('snooze-remove-$id'),
          icon: LucideIcons.x,
          tooltip: 'Remove snooze option ${index + 1}',
          onPressed: onRemove,
        ),
      ],
    );
  }
}

final _timePattern = RegExp(r'^([01]\d|2[0-3]):[0-5]\d$');

class const _WhenMenu({
  required final BridgeSnoozePreset preset,
  required final Future<bool> Function(BridgeSnoozePreset) onChanged,
}) extends StatelessWidget {
  static final _choices = [
    (BridgeSnoozeKind.after, SnoozeDay.today, 'In'),
    (BridgeSnoozeKind.at, SnoozeDay.today, 'Today'),
    (BridgeSnoozeKind.at, SnoozeDay.tomorrow, 'Tomorrow'),
    for (final day in _weekdays)
      (BridgeSnoozeKind.at, day, _weekdayNames[day]!),
  ];

  String get _current => preset.kind == .after
      ? 'In'
      : _choices
            .firstWhere(
              (choice) =>
                  choice.$1 == BridgeSnoozeKind.at && choice.$2 == preset.day,
            )
            .$3;

  @override
  Widget build(BuildContext context) =>
      MenuButton<(BridgeSnoozeKind, SnoozeDay, String)>(
        entries: (choose) => [
          for (final choice in _choices)
            MenuRow(
              label: choice.$3,
              checked: choice.$3 == _current,
              onTap: () => choose(choice),
            ),
        ],
        onSelected: (choice) {
          if (choice.$1 == preset.kind && choice.$2 == preset.day) return;
          onChanged(
            choice.$1 == .after
                ? _after(preset.kind == .after ? preset.minutes : 60)
                : _at(choice.$2, preset.kind == .at ? preset.time : '09:00'),
          );
        },
        trigger: (open) => SecondaryButton(label: _current, onPressed: open),
      );
}

class const _DurationFields({
  required final String name,
  required final BridgeSnoozePreset preset,
  required final Future<bool> Function(BridgeSnoozePreset) onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final unit = _unitOf(preset.minutes);
    final amount = preset.minutes ~/ unit;
    final maxAmount = _maxMinutes ~/ unit;
    return Row(
      mainAxisSize: .min,
      children: [
        SizedBox(
          width: 72,
          child: CommitTextField(
            key: const Key('snooze-amount'),
            name: name,
            value: '$amount',
            validate: (text) =>
                int.tryParse(text) == null ? 'Enter a number' : null,
            onCommit: (text) {
              final typed = int.parse(text).clamp(1, maxAmount).toInt();
              return onChanged(_after(typed * unit));
            },
          ),
        ),
        const SizedBox(width: WsMetrics.space2),
        Segments<int>(
          dense: true,
          options: [
            for (final entry in _units.entries)
              (entry.key, amount == 1 ? entry.value : '${entry.value}s'),
          ],
          selected: unit,
          onSelect: (next) =>
              onChanged(_after((amount * next).clamp(1, _maxMinutes).toInt())),
        ),
      ],
    );
  }
}
