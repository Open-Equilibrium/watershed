import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../hidden_characters.dart';
import '../menu.dart';
import '../rust/api/database.dart' show deviceZone;
import '../rust/api/details.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/agents_state.dart';
import '../session/arrived_routines.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import '../workspace/cell_values.dart' show zonePlace;
import 'arrived_routines.dart';
import 'restricted_automations.dart';
import 'session_card_rows.dart';

const _weekdayNames = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];

String schedulePlace(String? zone) =>
    zone == null || zone == deviceZone() ? '' : ' · ${zonePlace(zone)}';

String scheduleLabel(
  BridgeSchedule schedule,
  String? zone,
) => switch (schedule.kind) {
  .webhook => 'On webhook',
  .once => 'Once, ${onceLabel(schedule.runAt)}',
  .interval => _everyLabel(schedule.everyMs ?? 0),
  .fixedTime =>
    '${_daysLabel(schedule.weekdays)} at ${_timeLabel(schedule.timeOfDay)}${schedulePlace(zone)}',
};

String _timeLabel(String? time) {
  final at = DateTime.tryParse('2000-01-01 $time');
  return at == null ? '$time' : formatClock(at);
}

final _moment = RegExp(
  r'^\d{4}-\d\d-\d\d[Tt ](?:[01]\d|2[0-3]):[0-5]\d'
  r'(?::([0-5]\d)(?:\.(\d{1,9}))?)?(?:[Zz]|[+-]\d\d:?\d\d)$',
);

bool readsMoment(String? runAt) => _read(runAt ?? '') != null;

(DateTime, RegExpMatch)? _read(String runAt) =>
    switch ((DateTime.tryParse(runAt), _moment.firstMatch(runAt))) {
      (final at?, final match?) => (at.toUtc(), match),
      _ => null,
    };

String onceLabel(String? runAt, [Duration Function(DateTime at)? offsetAt]) {
  if (runAt == null) return 'at an unknown time';
  final read = _read(runAt);
  if (read == null) return escapeHidden(runAt);
  final (at, match) = read;
  final offsetOf = offsetAt ?? (at) => at.toLocal().timeZoneOffset;
  final offset = offsetOf(at);
  final local = at.add(offset);
  final second = match[1] ?? '00';
  final fraction = (match[2] ?? '').replaceFirst(RegExp(r'0+$'), '');
  final exact = [
    if (second != '00' || fraction.isNotEmpty) ':$second',
    if (fraction.isNotEmpty) '.$fraction',
  ].join();
  final clock = formatClock(local)
      .replaceFirstMapped(RegExp(r':\d\d'), (minute) => '${minute[0]}$exact');
  const day = Duration(days: 1);
  final repeated =
      {
        offsetOf(at.subtract(day)),
        offsetOf(at.add(day)),
      }.where((near) => offsetOf(local.subtract(near)) == near).length >
      1;
  return '${shortMonth(local)} ${local.day}, ${local.year}, $clock'
      '${repeated ? ' ${_offsetLabel(offset)}' : ''}';
}

String _offsetLabel(Duration offset) {
  final minutes = offset.inMinutes.abs();
  String two(int part) => '$part'.padLeft(2, '0');
  return 'UTC${offset.isNegative ? '-' : '+'}'
      '${two(minutes ~/ 60)}:${two(minutes % 60)}';
}

String _everyLabel(int ms) => ms % 60000 == 0
    ? 'Every ${ms ~/ 60000} min'
    : 'Every ${(ms / 1000).round()} sec';

String _daysLabel(List<int> days) {
  if (days.isEmpty) return 'Daily';
  if (days.length == 5 && days.every((day) => day >= 1 && day <= 5)) {
    return 'Weekdays';
  }
  return days.map((day) => _weekdayNames[day]).join(', ');
}

String nextLine(BridgeAutomation task, DateTime now) => switch (task) {
  BridgeAutomation(:final blockedByPolicy?) => blockedByPolicy,
  _ when task.schedule.kind == .webhook => 'listening',
  BridgeAutomation(:final nextRunMs?) => 'next ${_nextRun(nextRunMs, now)}',
  _ => 'not scheduled',
};

String automationLine(BridgeAutomation task, DateTime now, String? zone) {
  final off = task.blockedByPolicy == null && !task.enabled;
  return '${scheduleLabel(task.schedule, zone)} · '
      '${off ? 'paused' : nextLine(task, now)}';
}

const deliveryChoices = [
  (
    Delivery.queue,
    'Queue',
    'Waits for the current turn to finish, then starts a new turn.',
  ),
  (
    Delivery.steerOrStart,
    'Steer or start',
    'Steers the current turn when it can take new input. Otherwise works like '
        'Queue, which starts a new turn when the thread is idle.',
  ),
];

String _nextRun(int ms, DateTime now) {
  final diff = ms - now.millisecondsSinceEpoch;
  if (diff <= 0) return formatAgo(ms, now);
  final minutes = (diff / 60000).ceil();
  if (minutes < 2) return 'in under a minute';
  if (minutes < 60) return 'in ${minutes}m';
  final hours = (minutes / 60).round();
  if (hours < 24) return 'in ${hours}h';
  return 'in ${(hours / 24).round()}d';
}

class const AutomationsSection({
  super.key,
  required final SessionState state,
  required final List<BridgeAutomation> tasks,
  final HostAgent? hosted,
  required final bool divided,
  final VoidCallback? onAdd,
}) extends StatelessWidget {
  HostAgent? get _connected => state.thread.answered ? hosted : null;

  HostAgent? get _restricted => switch (hosted) {
    final hosted? when hosted.restricted => hosted,
    _ => null,
  };

  String? get _addRefused => switch (_restricted) {
    _ when !state.thread.answered =>
      'Liquid is not connected to ${state.hostNameOf(state.thread.address)}',
    final hosted? => '${hosted.title} does not have Full Access here.',
    null => null,
  };

  Widget? _add(BuildContext context) {
    if (onAdd == null) return null;
    final refused = _addRefused;
    final text = Text(
      'Add Automation…',
      key: const Key('add-routine'),
      style: smallStyle(
        refused == null ? context.ws.accent : context.ws.textDisabled,
      ),
    );
    return refused == null
        ? InkButton(onTap: onAdd, child: text)
        : Tooltip(message: refused, child: text);
  }

  MissingRoutines? get _missing => switch (hosted) {
    final hosted? => state.scheduledTasks.missingOf(hosted),
    null => null,
  };

  RoutineLimit? _limit(BridgeAutomation task) =>
      .of(hosted, () => state.scheduledTasks.accessOf(hosted!.host, task));

  @override
  Widget build(BuildContext context) =>
      hosted == null && !tasks.any((task) => task.schedule.kind == .fixedTime)
      ? _section(context)
      : ListenableBuilder(
          listenable: state.scheduledTasks,
          builder: (context, _) => _section(context),
        );

  static Widget _told(String text) => Told(text, child: _Caption(text));

  Widget _section(BuildContext context) => CardSection(
    divided: divided,
    children: [
      CardHeading(title: 'Automations', trailing: _add(context)),
      const _Caption('Only Automations managed by Liquid'),
      for (final task in tasks)
        _AutomationRow(
          key: ValueKey(task.identity),
          state: state,
          task: task,
          hosted: hosted,
          limit: _limit(task),
        ),
      for (final task in tasks)
        if (_limit(task)?.captionOf(task) case final caption?)
          _Caption(caption),
      if (_missing case final missing?)
        _told(
          missing.unfinished
              ? 'Some Automations may be missing here. The change to a new '
                    'thread is not finished.'
              : 'Some Automations may be missing here.',
        ),
      if (_restricted case final hosted? when tasks.isNotEmpty)
        _Caption(
          'Liquid can only show, pause and delete these. ${hosted.title} does '
          'not have Full Access here.',
        ),
      if (state.thread.arrived.value.isNotEmpty ||
          _connected?.agent.elsewhere != null)
        PausedRoutines(state: state, hosted: _connected),
    ],
  );
}

class const _Caption(final String text) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .fromLTRB(10, 0, WsMetrics.space1, WsMetrics.space1),
    child: Text(
      text,
      style: TextStyle(
        fontSize: WsMetrics.fsCaption,
        color: context.ws.textMuted,
      ),
    ),
  );
}

class const _AutomationRow({
  super.key,
  required final SessionState state,
  required final BridgeAutomation task,
  required final HostAgent? hosted,
  required final RoutineLimit? limit,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final thread = state.thread;
    final running = task.lastRun == .running;
    return CardRow(
      children: [
        Stack(
          clipBehavior: .none,
          children: [
            Icon(LucideIcons.calendarClock, size: 16, color: ws.textFaint),
            Positioned(
              right: -2,
              bottom: -2,
              child: ColourDot(automationColor(ws, task.lastRun), size: 6),
            ),
          ],
        ),
        Flexible(
          fit: limit == null ? .loose : .tight,
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .start,
            children: [
              Row(
                mainAxisSize: .min,
                spacing: WsMetrics.space2,
                children: [
                  Flexible(
                    child: OneLine(task.title, const TextStyle(height: 1.2)),
                  ),
                  if (task.lastRun == .queued)
                    Text('Queued', style: smallStyle(ws.accent)),
                ],
              ),
              OneLine(
                automationLine(
                  task,
                  .now(),
                  state.scheduledTasks.zoneOf(hosted?.host ?? thread.host),
                ),
                TextStyle(
                  fontSize: WsMetrics.fsCaption,
                  fontWeight: WsMetrics.fwRegular,
                  height: 1.2,
                  color: ws.textMuted,
                ),
              ),
            ],
          ),
        ),
        if ((hosted, limit) case (final hosted?, final limit?))
          RestrictedAutomationActions(
            state: state,
            hosted: hosted,
            limit: limit,
            task: task,
          )
        else ...[
          if (task.delivery case final delivery?)
            MenuButton<Delivery>(
              icon: delivery == .queue
                  ? LucideIcons.listOrdered
                  : LucideIcons.cornerUpRight,
              tooltip: 'Delivery',
              semanticsLabel: 'Delivery of ${task.title}',
              end: true,
              onSelected: (next) {
                if (next != delivery) {
                  unawaited(thread.setAutomationDelivery(task, next));
                }
              },
              entries: (choose) => [
                const MenuHeading('Delivery'),
                for (final (choice, name, meaning) in deliveryChoices)
                  MenuRow(
                    label: name,
                    description: meaning,
                    wrap: true,
                    checked: choice == delivery,
                    onTap: () => choose(choice),
                  ),
              ],
            ),
          if (task.schedule.kind != .webhook)
            LiquidIconButton(
              icon: LucideIcons.play,
              tooltip: 'Run now',
              semanticsLabel: 'Run ${task.title} now',
              onPressed: running
                  ? null
                  : () => unawaited(thread.runAutomation(task)),
              disabledReason: 'Already running',
            ),
          SizedBox(
            width: 36,
            height: 24,
            child: FittedBox(
              child: Semantics(
                label: task.enabled
                    ? 'Pause ${task.title}'
                    : 'Resume ${task.title}',
                child: Switch(
                  value: task.enabled,
                  onChanged: (on) =>
                      unawaited(thread.setAutomationEnabled(task, on)),
                ),
              ),
            ),
          ),
        ],
      ],
    );
  }
}

Color automationColor(WsPalette ws, BridgeRunStatus status) => switch (status) {
  .never => ws.textFaint,
  .queued || .running => ws.accent,
  .succeeded => ws.success,
  .failed => ws.danger,
};
