import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/details.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_card_rows.dart';

const _weekdayNames = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];

String scheduleLabel(BridgeSchedule schedule) => switch (schedule.kind) {
  BridgeScheduleKind.webhook => 'On webhook',
  BridgeScheduleKind.once => 'Once, ${_onceLabel(schedule.runAt)}',
  BridgeScheduleKind.interval => _everyLabel(schedule.everyMs ?? 0),
  BridgeScheduleKind.fixedTime =>
    '${_daysLabel(schedule.weekdays)} at ${_timeLabel(schedule.timeOfDay)}',
};

String _timeLabel(String? time) {
  final at = DateTime.tryParse('2000-01-01 $time');
  return at == null ? '$time' : formatClock(at);
}

String _onceLabel(String? runAt) {
  final at = DateTime.tryParse(runAt ?? '')?.toLocal();
  if (at == null) return 'at an unknown time';
  return '${shortMonth(at)} ${at.day}, ${at.year}, ${formatClock(at)}';
}

String _everyLabel(int ms) => ms % 60000 == 0
    ? 'Every ${ms ~/ 60000} min'
    : 'Every ${(ms / 1000).round()} sec';

String _daysLabel(Iterable<BigInt> weekdays) {
  final days = [for (final day in weekdays) day.toInt()];
  if (days.isEmpty) return 'Daily';
  if (days.length == 5 && days.every((day) => day >= 1 && day <= 5)) {
    return 'Weekdays';
  }
  return days.map((day) => _weekdayNames[day]).join(', ');
}

String automationLine(BridgeAutomation task, DateTime now) {
  final schedule = scheduleLabel(task.schedule);
  final policy = task.blockedByPolicy;
  if (policy != null) return '$schedule · $policy';
  if (!task.enabled) return '$schedule · paused';
  if (task.schedule.kind == BridgeScheduleKind.webhook) {
    return '$schedule · listening';
  }
  final next = task.nextRunMs;
  return '$schedule · '
      '${next == null ? 'not scheduled' : 'next ${_nextRun(next, now)}'}';
}

const deliveryChoices = [
  (
    BridgeDelivery.queue,
    'Queue',
    'Waits for the current turn to finish, then starts a new turn.',
  ),
  (
    BridgeDelivery.steerOrStart,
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

class AutomationsSection extends StatelessWidget {
  const AutomationsSection({
    super.key,
    required this.state,
    required this.tasks,
    required this.divided,
    this.onAdd,
  });

  final SessionState state;
  final List<BridgeAutomation> tasks;
  final bool divided;
  final VoidCallback? onAdd;

  @override
  Widget build(BuildContext context) => CardSection(
    divided: divided,
    children: [
      CardHeading(
        title: 'Automations',
        trailing: onAdd == null
            ? null
            : InkWell(
                key: const Key('add-routine'),
                onTap: onAdd,
                child: Text(
                  'Add routine…',
                  style: smallStyle(context.ws.accent),
                ),
              ),
      ),
      for (final task in tasks) _AutomationRow(state: state, task: task),
    ],
  );
}

class _AutomationRow extends StatelessWidget {
  const _AutomationRow({required this.state, required this.task});

  final SessionState state;
  final BridgeAutomation task;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final thread = state.thread;
    final running = task.lastRun == BridgeRunStatus.running;
    return CardRow(
      children: [
        Stack(
          clipBehavior: Clip.none,
          children: [
            Icon(LucideIcons.calendarClock, size: 16, color: ws.textFaint),
            Positioned(
              right: -2,
              bottom: -2,
              child: Container(
                width: 6,
                height: 6,
                decoration: BoxDecoration(
                  color: automationColor(ws, task.lastRun),
                  shape: BoxShape.circle,
                ),
              ),
            ),
          ],
        ),
        Flexible(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                mainAxisSize: MainAxisSize.min,
                spacing: WsMetrics.space2,
                children: [
                  Flexible(
                    child: Text(
                      task.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(height: 1.2),
                    ),
                  ),
                  if (task.lastRun == BridgeRunStatus.queued)
                    Text('Queued', style: smallStyle(ws.accent)),
                ],
              ),
              Text(
                automationLine(task, DateTime.now()),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: WsMetrics.fsCaption,
                  fontWeight: WsMetrics.fwRegular,
                  height: 1.2,
                  color: ws.textMuted,
                ),
              ),
            ],
          ),
        ),
        if (task.delivery case final delivery?)
          MenuButton<BridgeDelivery>(
            icon: delivery == BridgeDelivery.queue
                ? LucideIcons.listOrdered
                : LucideIcons.cornerUpRight,
            tooltip: 'Delivery',
            semanticsLabel: 'Delivery of ${task.title}',
            end: true,
            onSelected: (next) {
              if (next != delivery) {
                unawaited(thread.setAutomationDelivery(task.id, next));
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
        if (task.schedule.kind != BridgeScheduleKind.webhook)
          LiquidIconButton(
            icon: LucideIcons.play,
            tooltip: 'Run now',
            semanticsLabel: 'Run ${task.title} now',
            onPressed: running
                ? null
                : () => unawaited(thread.runAutomation(task.id)),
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
                    unawaited(thread.setAutomationEnabled(task.id, on)),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

Color automationColor(WsPalette ws, BridgeRunStatus status) => switch (status) {
  BridgeRunStatus.never => ws.textFaint,
  BridgeRunStatus.queued || BridgeRunStatus.running => ws.accent,
  BridgeRunStatus.succeeded => ws.success,
  BridgeRunStatus.failed => ws.danger,
};
