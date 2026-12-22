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

class LimitNotice extends StatefulWidget {
  const LimitNotice({
    super.key,
    required this.state,
    required this.limit,
    required this.asking,
  });

  final SessionState state;
  final BridgeLimitPause limit;
  final bool asking;

  @override
  State<LimitNotice> createState() => _LimitNoticeState();
}

class _LimitNoticeState extends State<LimitNotice> {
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
            _Choice.resume,
            resumes != null
                ? 'Cancel auto-resume'
                : passed
                ? 'Resume now'
                : 'Resume at reset',
            () => _change(_Choice.resume, resume: resumes == null),
          ),
          const SizedBox(width: WsMetrics.space1),
          if (snoozed || !passed)
            _button(
              _Choice.snooze,
              snoozed ? 'Wake now' : 'Snooze until reset',
              () => _change(_Choice.snooze, snooze: !snoozed),
            ),
        ],
      ],
    );
  }

  DateTime? _at(int? ms) =>
      ms == null ? null : DateTime.fromMillisecondsSinceEpoch(ms);

  Widget _button(_Choice choice, String label, VoidCallback onPressed) =>
      switch (_saving) {
        _Choice.none => GhostButton(label: label, onPressed: onPressed),
        final saving => Padding(
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
          child: Text(
            saving == choice ? 'Saving...' : label,
            style: smallStyle(context.ws.textMuted),
          ),
        ),
      };
}

enum _Choice { none, resume, snooze }
