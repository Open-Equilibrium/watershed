import 'package:flutter/material.dart';

import '../controls.dart';
import '../hidden_characters.dart';
import '../owned_subtree.dart';
import '../rust/api/agents.dart';
import '../rust/api/details.dart';
import '../session/routine_access.dart';
import 'card_automations.dart';

const _raise = 'until you give this routine Full Access in T3 Code.';

String _runs(BridgeSchedule? schedule) {
  if (schedule == null) return 'on its schedule.';
  final label = scheduleLabel(schedule);
  final shown = schedule.kind == .fixedTime && schedule.weekdays.isNotEmpty
      ? label.replaceFirst('Weekdays', 'weekdays')
      : '${label[0].toLowerCase()}${label.substring(1)}';
  return 'on its schedule: $shown.';
}

Future<bool> confirmApplyLimited(
  BuildContext context,
  BridgeAgentChange change, {
  required String host,
}) async {
  final routine = change.routine;
  final paused = routine?.enabled == false;
  final can = paused
      ? 'Liquid can delete it, but cannot turn it on $_raise'
      : 'Liquid can pause or delete it, but cannot turn it on again $_raise';
  final text = [
    paused
        ? 'It will be added on $host, paused.'
        : 'It will run on $host ${_runs(routine?.schedule)}',
    if (change.routineAccess == .limited)
      can
    else
      'Liquid could not read its permission mode. If it does not have Full '
          'Access, $can',
  ].join(' ');
  return await showOwnedDialog<bool>(
        context: context,
        builder: (dialog) => ActionDialog(
          title: routine == null
              ? 'Apply this routine?'
              : 'Apply “${escapeHidden(routine.title)}”?',
          cancelled: false,
          actions: [
            PrimaryButton(
              label: 'Apply',
              onPressed: () => Navigator.of(dialog).pop(true),
            ),
          ],
          children: [Text(text, style: DangerDialog.text(dialog))],
        ),
      ) ??
      false;
}
