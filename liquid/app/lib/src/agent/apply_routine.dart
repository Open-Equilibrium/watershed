import 'package:flutter/material.dart';

import '../confirm.dart';
import '../hidden_characters.dart';
import '../rust/api/agents.dart';
import '../rust/api/details.dart';
import '../session/routine_access.dart';
import 'card_automations.dart';

const _raise = 'until you give this Automation Full Access in T3 Code.';

String _runs(BridgeSchedule? schedule, String? zone) {
  if (schedule == null) return 'on its schedule.';
  final label = scheduleLabel(schedule, zone);
  final shown = schedule.kind == .fixedTime && schedule.weekdays.isNotEmpty
      ? label.replaceFirst('Weekdays', 'weekdays')
      : '${label[0].toLowerCase()}${label.substring(1)}';
  return 'on its schedule: $shown.';
}

Future<bool> confirmApplyLimited(
  BuildContext context,
  BridgeAgentChange change, {
  required String host,
  required String? zone,
}) {
  final routine = change.routine;
  final paused = routine?.enabled == false;
  final can = paused
      ? 'Liquid can delete it, but cannot turn it on $_raise'
      : 'Liquid can pause or delete it, but cannot turn it on again $_raise';
  final text = [
    paused
        ? 'It will be added on $host, paused.'
        : 'It will run on $host ${_runs(routine?.schedule, zone)}',
    if (change.routineAccess == .limited)
      can
    else
      'Liquid could not read its permission mode. If it does not have Full '
          'Access, $can',
  ].join(' ');
  return confirmAction(
    context,
    title: routine == null
        ? 'Apply this Automation?'
        : 'Apply “${escapeHidden(routine.title)}”?',
    action: 'Apply',
    text: text,
  );
}
