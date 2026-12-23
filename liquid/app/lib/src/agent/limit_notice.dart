import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/timeline.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'notice_box.dart';
import 'ticking.dart';

class const LimitNotice({
  super.key,
  required final SessionState state,
  required final BridgeLimitPause limit,
  required final bool asking,
}) extends StatefulWidget {
  @override
  State<LimitNotice> createState() => _LimitNoticeState();
}

class _LimitNoticeState() extends State<LimitNotice> {
  var _saving = _Choice.none;

  Future<void> _change(_Choice choice, {bool? resume, bool? snooze}) async {
    setState(() => _saving = choice);
    await widget.state.thread.recoverFromLimit(resume: resume, snooze: snooze);
    if (mounted) setState(() => _saving = _Choice.none);
  }

  @override
  Widget build(BuildContext context) =>
      Ticking(every: const Duration(seconds: 15), builder: _build);

  Widget _build(BuildContext context) {
    final limit = widget.limit;
    final now = widget.state.clock();
    final reset = _at(limit.resetMs?.toInt());
    final passed = reset != null && !reset.isAfter(now);
    final resumes = _at(limit.resumesMs?.toInt());
    final upcoming = resumes != null && resumes.isAfter(now);
    final snoozed = limit.snoozed && !passed;
    final description = upcoming
        ? 'Resumes ${formatDayAware(resumes, now)}'
        : reset == null
        ? 'Reset time unavailable; retry manually'
        : '${passed ? 'Reset' : 'Resets'} ${formatDayAware(reset, now)}';
    return NoticeBox(
      icon: LucideIcons.triangleAlert,
      iconColor: context.ws.warning,
      title: 'Usage limit reached',
      description: description,
      actions: [
        if (limit.schedulable && !widget.asking) ...[
          _button(
            .resume,
            resumes != null
                ? 'Cancel auto-resume'
                : passed
                ? 'Resume now'
                : 'Resume at reset',
            () => _change(.resume, resume: resumes == null),
          ),
          const SizedBox(width: WsMetrics.space1),
          if (snoozed || !passed)
            _button(
              .snooze,
              snoozed ? 'Wake now' : 'Snooze until reset',
              () => _change(.snooze, snooze: !snoozed),
            ),
        ],
      ],
    );
  }

  DateTime? _at(int? ms) => ms == null ? null : .fromMillisecondsSinceEpoch(ms);

  Widget _button(_Choice choice, String label, VoidCallback onPressed) =>
      switch (_saving) {
        _Choice.none => GhostButton(label: label, onPressed: onPressed),
        final saving => Padding(
          padding: const .symmetric(horizontal: WsMetrics.space2),
          child: Text(
            saving == choice ? 'Saving...' : label,
            style: smallStyle(context.ws.textMuted),
          ),
        ),
      };
}

enum _Choice() {
  none,
  resume,
  snooze,
}
