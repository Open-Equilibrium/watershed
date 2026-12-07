import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

/// T3 Code's default snooze options, which T3 uses until the person changes them.
const defaultSnoozePresets = [
  BridgeSnoozePreset(
    kind: BridgeSnoozeKind.after,
    minutes: 60,
    day: BridgeSnoozeDay.today,
    time: '',
  ),
  BridgeSnoozePreset(
    kind: BridgeSnoozeKind.after,
    minutes: 180,
    day: BridgeSnoozeDay.today,
    time: '',
  ),
  BridgeSnoozePreset(
    kind: BridgeSnoozeKind.at,
    minutes: 0,
    day: BridgeSnoozeDay.today,
    time: '18:00',
  ),
  BridgeSnoozePreset(
    kind: BridgeSnoozeKind.at,
    minutes: 0,
    day: BridgeSnoozeDay.tomorrow,
    time: '09:00',
  ),
  BridgeSnoozePreset(
    kind: BridgeSnoozeKind.at,
    minutes: 0,
    day: BridgeSnoozeDay.monday,
    time: '09:00',
  ),
];

const _maxPresets = 8;
const _maxMinutes = 30 * 24 * 60;
const _weekdays = [
  BridgeSnoozeDay.sunday,
  BridgeSnoozeDay.monday,
  BridgeSnoozeDay.tuesday,
  BridgeSnoozeDay.wednesday,
  BridgeSnoozeDay.thursday,
  BridgeSnoozeDay.friday,
  BridgeSnoozeDay.saturday,
];
const _weekdayNames = {
  BridgeSnoozeDay.sunday: 'Sunday',
  BridgeSnoozeDay.monday: 'Monday',
  BridgeSnoozeDay.tuesday: 'Tuesday',
  BridgeSnoozeDay.wednesday: 'Wednesday',
  BridgeSnoozeDay.thursday: 'Thursday',
  BridgeSnoozeDay.friday: 'Friday',
  BridgeSnoozeDay.saturday: 'Saturday',
};

/// One option as the snooze menu shows it: its label, its wake time and the time's text.
class SnoozeMenuItem {
  const SnoozeMenuItem({
    required this.label,
    required this.when,
    required this.wake,
  });

  final String label;
  final String when;
  final DateTime wake;
}

/// What a snooze option resolves to at [now], or null when it has already passed for today.
SnoozeMenuItem? resolveSnoozePreset(BridgeSnoozePreset preset, DateTime now) {
  final time = DateFormat.jm();
  if (preset.kind == BridgeSnoozeKind.after) {
    final wake = now.add(Duration(minutes: preset.minutes));
    return SnoozeMenuItem(
      label: _durationLabel(preset.minutes),
      when: _sameDay(wake, now)
          ? time.format(wake)
          : '${DateFormat.E().format(wake)} ${time.format(wake)}',
      wake: wake,
    );
  }
  final daysAhead = switch (preset.day) {
    BridgeSnoozeDay.today => 0,
    BridgeSnoozeDay.tomorrow => 1,
    _ => _weekdayDaysAhead(preset.day, now),
  };
  final hour = int.parse(preset.time.substring(0, 2));
  final minute = int.parse(preset.time.substring(3));
  final wake = DateTime(now.year, now.month, now.day + daysAhead, hour, minute);
  if (!wake.isAfter(now)) return null;
  // The label names the day, except for a Monday that is further off than tomorrow.
  final namesDay = !(daysAhead > 1 && preset.day == BridgeSnoozeDay.monday);
  return SnoozeMenuItem(
    label: _atLabel(preset.day, daysAhead, hour),
    when: namesDay || _sameDay(wake, now)
        ? time.format(wake)
        : '${DateFormat.E().format(wake)} ${time.format(wake)}',
    wake: wake,
  );
}

/// The snooze menu at [now]: the resolved options soonest first, one per minute, then
/// Indefinitely. Labels that repeat name their wake too.
List<String> snoozeMenuLabels(List<BridgeSnoozePreset> presets, DateTime now) {
  final items = [
    for (final preset in presets) ?resolveSnoozePreset(preset, now),
  ]..sort((a, b) => a.wake.compareTo(b.wake));
  final seen = <int>{};
  final menu = [
    for (final item in items)
      if (seen.add(item.wake.millisecondsSinceEpoch ~/ 60000)) item,
  ];
  final repeated = {
    for (final item in menu)
      if (menu.where((other) => other.label == item.label).length > 1)
        item.label,
  };
  return [
    for (final item in menu)
      repeated.contains(item.label) ? '${item.label} ${item.when}' : item.label,
    'Indefinitely',
  ];
}

/// Orders options soonest wake first, options that have no wake right now last.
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

/// Whether two lists hold the same options, in any order.
bool sameSnoozePresets(
  List<BridgeSnoozePreset> left,
  List<BridgeSnoozePreset> right,
) {
  String id(BridgeSnoozePreset preset) => preset.kind == BridgeSnoozeKind.after
      ? 'after:${preset.minutes}'
      : 'at:${preset.day.name}:${preset.time}';
  final leftIds = left.map(id).toList()..sort();
  final rightIds = right.map(id).toList()..sort();
  if (leftIds.length != rightIds.length) return false;
  return leftIds.indexed.every((entry) => entry.$2 == rightIds[entry.$1]);
}

String _durationLabel(int minutes) {
  if (minutes % (24 * 60) == 0) {
    return _plural(minutes ~/ (24 * 60), 'day');
  }
  if (minutes % 60 == 0) return _plural(minutes ~/ 60, 'hour');
  return _plural(minutes, 'minute');
}

String _plural(int count, String unit) =>
    'In $count $unit${count == 1 ? '' : 's'}';

String _atLabel(BridgeSnoozeDay day, int daysAhead, int hour) {
  if (daysAhead == 0) {
    return hour < 12
        ? 'This morning'
        : hour < 17
        ? 'This afternoon'
        : 'This evening';
  }
  if (daysAhead == 1) return 'Tomorrow';
  if (day == BridgeSnoozeDay.monday) return 'Next week';
  final name = _weekdayNames[day]!;
  return daysAhead == 7 ? 'Next $name' : name;
}

int _weekdayDaysAhead(BridgeSnoozeDay day, DateTime now) {
  final ahead = (_weekdays.indexOf(day) - now.weekday % 7 + 7) % 7;
  return ahead == 0 ? 7 : ahead;
}

bool _sameDay(DateTime a, DateTime b) =>
    a.year == b.year && a.month == b.month && a.day == b.day;

/// T3 Code's snooze options: the choices every snooze menu offers, edited as rows that save at
/// once and list soonest first. Each row says what its option resolves to, or why it does not.
class SnoozeOptionsEditor extends StatefulWidget {
  const SnoozeOptionsEditor({
    super.key,
    required this.presets,
    required this.onSave,
  });

  final List<BridgeSnoozePreset> presets;
  final ValueChanged<List<BridgeSnoozePreset>> onSave;

  @override
  State<SnoozeOptionsEditor> createState() => _SnoozeOptionsEditorState();
}

class _SnoozeOptionsEditorState extends State<SnoozeOptionsEditor> {
  late List<BridgeSnoozePreset> _presets = widget.presets;

  @override
  void didUpdateWidget(SnoozeOptionsEditor old) {
    super.didUpdateWidget(old);
    if (!identical(old.presets, widget.presets)) _presets = widget.presets;
  }

  void _save(List<BridgeSnoozePreset> presets) {
    final sorted = sortSnoozePresets(presets, DateTime.now());
    setState(() => _presets = sorted);
    widget.onSave(sorted);
  }

  void _replace(int index, BridgeSnoozePreset next) => _save([
    for (final (at, preset) in _presets.indexed) at == index ? next : preset,
  ]);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final now = DateTime.now();
    final menu = snoozeMenuLabels(_presets, now);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (final (index, preset) in _presets.indexed)
          Padding(
            padding: const EdgeInsets.only(bottom: WsMetrics.space2),
            child: _SnoozeOptionRow(
              key: ValueKey('snooze-option-$index'),
              index: index,
              preset: preset,
              now: now,
              onChanged: (next) => _replace(index, next),
              onRemove: () => _save([
                for (final (at, other) in _presets.indexed)
                  if (at != index) other,
              ]),
            ),
          ),
        Text(
          'Menu now: ${menu.join(' · ')}',
          style: TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsSmall),
        ),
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
                onPressed: () => _save([..._presets, _nextCandidate(_presets)]),
              ),
          ],
        ),
      ],
    );
  }
}

/// Offered in order when adding, skipping any option already in the list.
BridgeSnoozePreset _nextCandidate(List<BridgeSnoozePreset> presets) {
  final candidates = [
    ...defaultSnoozePresets,
    const BridgeSnoozePreset(
      kind: BridgeSnoozeKind.after,
      minutes: 30,
      day: BridgeSnoozeDay.today,
      time: '',
    ),
    const BridgeSnoozePreset(
      kind: BridgeSnoozeKind.at,
      minutes: 0,
      day: BridgeSnoozeDay.saturday,
      time: '09:00',
    ),
    const BridgeSnoozePreset(
      kind: BridgeSnoozeKind.after,
      minutes: 24 * 60,
      day: BridgeSnoozeDay.today,
      time: '',
    ),
  ];
  return candidates.firstWhere(
    (candidate) =>
        !presets.any((preset) => sameSnoozePresets([preset], [candidate])),
    orElse: () => const BridgeSnoozePreset(
      kind: BridgeSnoozeKind.after,
      minutes: 60,
      day: BridgeSnoozeDay.today,
      time: '',
    ),
  );
}

class _SnoozeOptionRow extends StatelessWidget {
  const _SnoozeOptionRow({
    super.key,
    required this.index,
    required this.preset,
    required this.now,
    required this.onChanged,
    required this.onRemove,
  });

  final int index;
  final BridgeSnoozePreset preset;
  final DateTime now;
  final ValueChanged<BridgeSnoozePreset> onChanged;
  final VoidCallback onRemove;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final resolved = resolveSnoozePreset(preset, now);
    return Row(
      children: [
        _WhenMenu(preset: preset, onChanged: onChanged),
        const SizedBox(width: WsMetrics.space2),
        if (preset.kind == BridgeSnoozeKind.after)
          _DurationFields(preset: preset, onChanged: onChanged)
        else ...[
          Text(
            'at',
            style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall),
          ),
          const SizedBox(width: WsMetrics.space2),
          SizedBox(
            width: 72,
            child: CommitTextField(
              key: Key('snooze-time-$index'),
              value: preset.time,
              hint: 'HH:MM',
              validate: (text) =>
                  _timePattern.hasMatch(text) ? null : 'Enter a time as HH:MM',
              onCommit: (time) => onChanged(_withTime(preset, time)),
            ),
          ),
        ],
        const Spacer(),
        Flexible(
          child: Text(
            resolved == null
                ? 'Passed for today'
                : '${resolved.label} ${resolved.when}',
            overflow: TextOverflow.ellipsis,
            style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall),
          ),
        ),
        LiquidIconButton(
          key: Key('snooze-remove-$index'),
          icon: LucideIcons.x,
          tooltip: 'Remove snooze option ${index + 1}',
          onPressed: onRemove,
        ),
      ],
    );
  }
}

final _timePattern = RegExp(r'^([01]\d|2[0-3]):[0-5]\d$');

BridgeSnoozePreset _withTime(BridgeSnoozePreset preset, String time) =>
    BridgeSnoozePreset(
      kind: preset.kind,
      minutes: preset.minutes,
      day: preset.day,
      time: time,
    );

class _WhenMenu extends StatelessWidget {
  const _WhenMenu({required this.preset, required this.onChanged});

  final BridgeSnoozePreset preset;
  final ValueChanged<BridgeSnoozePreset> onChanged;

  static const _choices = [
    (BridgeSnoozeKind.after, BridgeSnoozeDay.today, 'In'),
    (BridgeSnoozeKind.at, BridgeSnoozeDay.today, 'Today'),
    (BridgeSnoozeKind.at, BridgeSnoozeDay.tomorrow, 'Tomorrow'),
    (BridgeSnoozeKind.at, BridgeSnoozeDay.monday, 'Monday'),
    (BridgeSnoozeKind.at, BridgeSnoozeDay.tuesday, 'Tuesday'),
    (BridgeSnoozeKind.at, BridgeSnoozeDay.wednesday, 'Wednesday'),
    (BridgeSnoozeKind.at, BridgeSnoozeDay.thursday, 'Thursday'),
    (BridgeSnoozeKind.at, BridgeSnoozeDay.friday, 'Friday'),
    (BridgeSnoozeKind.at, BridgeSnoozeDay.saturday, 'Saturday'),
    (BridgeSnoozeKind.at, BridgeSnoozeDay.sunday, 'Sunday'),
  ];

  String get _current => preset.kind == BridgeSnoozeKind.after
      ? 'In'
      : _choices
            .firstWhere(
              (choice) =>
                  choice.$1 == BridgeSnoozeKind.at && choice.$2 == preset.day,
            )
            .$3;

  @override
  Widget build(BuildContext context) =>
      MenuButton<(BridgeSnoozeKind, BridgeSnoozeDay, String)>(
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
            choice.$1 == BridgeSnoozeKind.after
                ? BridgeSnoozePreset(
                    kind: BridgeSnoozeKind.after,
                    minutes: preset.kind == BridgeSnoozeKind.after
                        ? preset.minutes
                        : 60,
                    day: BridgeSnoozeDay.today,
                    time: '',
                  )
                : BridgeSnoozePreset(
                    kind: BridgeSnoozeKind.at,
                    minutes: 0,
                    day: choice.$2,
                    time: preset.kind == BridgeSnoozeKind.at
                        ? preset.time
                        : '09:00',
                  ),
          );
        },
        trigger: (open) => SecondaryButton(label: _current, onPressed: open),
      );
}

class _DurationFields extends StatelessWidget {
  const _DurationFields({required this.preset, required this.onChanged});

  final BridgeSnoozePreset preset;
  final ValueChanged<BridgeSnoozePreset> onChanged;

  static const _units = {1: 'minute', 60: 'hour', 1440: 'day'};

  @override
  Widget build(BuildContext context) {
    final unit = preset.minutes % 1440 == 0
        ? 1440
        : preset.minutes % 60 == 0
        ? 60
        : 1;
    final amount = preset.minutes ~/ unit;
    final maxAmount = _maxMinutes ~/ unit;
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        SizedBox(
          width: 72,
          child: CommitTextField(
            key: const Key('snooze-amount'),
            value: '$amount',
            validate: (text) =>
                int.tryParse(text) == null ? 'Enter a number' : null,
            onCommit: (text) {
              final typed = int.parse(text).clamp(1, maxAmount).toInt();
              onChanged(_duration(typed * unit));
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
          onSelect: (next) => onChanged(
            _duration((amount * next).clamp(1, _maxMinutes).toInt()),
          ),
        ),
      ],
    );
  }

  BridgeSnoozePreset _duration(int minutes) => BridgeSnoozePreset(
    kind: BridgeSnoozeKind.after,
    minutes: minutes,
    day: BridgeSnoozeDay.today,
    time: '',
  );
}
