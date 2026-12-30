import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../hidden_characters.dart';
import '../owned_subtree.dart';
import '../rust/api/details.dart';
import '../session/agents_state.dart';
import '../session/routine_access.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/confirm_danger.dart';

class const RoutineLimit._(
  final HostAgent? _agent,
  final RoutineAccess _access,
) {
  static RoutineLimit? of(HostAgent? hosted, RoutineAccess Function() access) {
    if (hosted == null) return null;
    if (hosted.restricted) return ._(hosted, .limited);
    final known = access();
    return known == .full ? null : ._(null, known);
  }

  String get refused => switch ((_agent, _access)) {
    (final agent?, _) => '${agent.title} does not have Full Access there',
    (_, .limited) => 'This routine does not have Full Access there',
    _ => 'Liquid could not read the permission mode of this routine',
  };

  String get noReturn => switch ((_agent, _access)) {
    (final agent?, _) =>
      'Liquid cannot turn it on again, because ${agent.title} does not have '
          'Full Access there.',
    (_, .limited) =>
      'Liquid cannot turn it on again, because this routine does not have '
          'Full Access there.',
    _ =>
      'Liquid may not be able to turn it on again, because it could not read '
          'the permission mode of this routine.',
  };

  String? captionOf(BridgeAutomation task) {
    final title = '“${escapeHidden(task.title)}”';
    return switch ((_agent, _access)) {
      (null, .limited) =>
        'Liquid can only show, pause and delete $title. This routine does not '
            'have Full Access here.',
      (null, .unknown) =>
        'Liquid could not read the permission mode of $title. Until it can, '
            'Liquid only shows, pauses and deletes it.',
      _ => null,
    };
  }
}

Future<bool> confirmPauseForGood(
  BuildContext context,
  BridgeAutomation task, {
  required RoutineLimit limit,
  required String host,
}) async =>
    await showOwnedDialog<bool>(
      context: context,
      builder: (dialog) => ActionDialog(
        title: 'Pause “${escapeHidden(task.title)}”?',
        cancelled: false,
        actions: [
          PrimaryButton(
            label: 'Pause',
            onPressed: () => Navigator.of(dialog).pop(true),
          ),
        ],
        children: [
          Text(
            'It stops running on $host. ${limit.noReturn}',
            style: DangerDialog.text(dialog),
          ),
        ],
      ),
    ) ??
    false;

Future<bool> confirmDeleteForGood(
  BuildContext context,
  BridgeAutomation task, {
  required String host,
}) => confirmDanger(
  context,
  title: 'Delete “${escapeHidden(task.title)}”?',
  action: 'Delete',
  text: 'This deletes the routine on $host. Liquid cannot bring it back.',
);

class const RestrictedAutomationActions({
  super.key,
  required final SessionState state,
  required final HostAgent hosted,
  required final RoutineLimit limit,
  required final BridgeAutomation task,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final thread = state.thread;
    final host = state.hostNameOf(hosted.address);
    Widget action(
      String label,
      Future<bool> Function(BuildContext context) confirm,
      Future<void> Function() run,
    ) => Semantics(
      container: true,
      button: true,
      label: '$label ${task.title}',
      child: InkWell(
        onTap: () async {
          if (!await confirm(context)) return;
          await state.agents.onSameRoutine(thread, task, run);
        },
        child: ExcludeSemantics(
          child: Text(label, style: smallStyle(context.ws.accent)),
        ),
      ),
    );
    return Row(
      mainAxisSize: .min,
      spacing: WsMetrics.space2,
      children: [
        if (task.enabled)
          action(
            'Pause…',
            (context) =>
                confirmPauseForGood(context, task, limit: limit, host: host),
            () => thread.setAutomationEnabled(task, false),
          ),
        action(
          'Delete…',
          (context) => confirmDeleteForGood(context, task, host: host),
          () => state.agents.deleteRoutine(hosted, task),
        ),
      ],
    );
  }
}
