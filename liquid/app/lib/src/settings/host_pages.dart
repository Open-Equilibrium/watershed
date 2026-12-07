import 'package:flutter/material.dart';

import '../rust/api/session.dart';
import '../session/backend.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

/// T3 Code's Auto-settle: a thread settles when its pull request merges, or after a number of days
/// without activity (T3's sidebarAutoSettle settings).
class ThreadsPane extends StatelessWidget {
  const ThreadsPane({super.key, required this.host});

  final HostBackend host;

  @override
  Widget build(BuildContext context) => HostSettingsPane(
    host: host,
    title: 'Threads',
    builder: (context, settings, save) {
      final days = settings.settleAfterDays;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const _SectionTitle('Auto-settle'),
          SettingRow(
            title: 'Auto-settle merged threads',
            description: 'Settle a thread when its pull request merges. Closed pull requests still settle automatically.',
            control: SettingSwitch(
              key: const Key('auto-settle-merged'),
              value: settings.settleOnMerge,
              onChanged: (on) => save(
                BridgeHostSettingsPatch(
                  settleOnMerge: on,
                  settleAfterOff: false,
                ),
              ),
            ),
          ),
          SettingRow(
            title: 'Auto-settle inactive threads',
            description: 'Sidebar threads with no activity for this long settle automatically.',
            control: SettingSwitch(
              key: const Key('auto-settle-inactive'),
              value: days != null,
              onChanged: (on) => save(
                on
                    ? const BridgeHostSettingsPatch(
                        settleAfterDays: 7,
                        settleAfterOff: false,
                      )
                    : const BridgeHostSettingsPatch(settleAfterOff: true),
              ),
            ),
          ),
          if (days != null) ...[
            SettingRow(
              title: 'Days of inactivity before auto-settle',
              description:
                  'Any new activity un-settles a thread automatically.',
              control: _DaysField(
                key: const Key('auto-settle-days'),
                days: days,
                onCommit: (days) => save(
                  BridgeHostSettingsPatch(
                    settleAfterDays: days,
                    settleAfterOff: false,
                  ),
                ),
              ),
            ),
            SettingRow(
              title: 'Keep threads with a PR',
              description: 'Inactivity does not settle threads with a pull request. Merge and close still do.',
              control: SettingSwitch(
                key: const Key('keep-pull-requests'),
                value: settings.keepPullRequests,
                onChanged: (on) => save(
                  BridgeHostSettingsPatch(
                    keepPullRequests: on,
                    settleAfterOff: false,
                  ),
                ),
              ),
            ),
          ],
        ],
      );
    },
  );
}

/// T3 Code's Worktrees page, its Creation section.
class WorktreesPane extends StatelessWidget {
  const WorktreesPane({super.key, required this.host});

  final HostBackend host;

  @override
  Widget build(BuildContext context) => HostSettingsPane(
    host: host,
    title: 'Worktrees',
    builder: (context, settings, save) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const _SectionTitle('Creation'),
        SettingRow(
          title: 'Start from remote',
          description: 'Uses the latest commit of the base branch’s tracked remote branch, even if its name differs. Otherwise uses the same-named branch on origin. Uses your local branch if that remote branch is missing.',
          control: SettingSwitch(
            key: const Key('start-from-remote'),
            value: settings.startFromRemote,
            onChanged: (on) => save(
              BridgeHostSettingsPatch(
                startFromRemote: on,
                settleAfterOff: false,
              ),
            ),
          ),
        ),
      ],
    ),
  );
}

class _SectionTitle extends StatelessWidget {
  const _SectionTitle(this.title);

  final String title;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: WsMetrics.space3),
    child: Text(
      title,
      style: TextStyle(
        color: context.ws.textMuted,
        fontSize: WsMetrics.fsSmall,
        fontWeight: WsMetrics.fwMedium,
      ),
    ),
  );
}

/// The inactivity days, 1 to 90 as T3 Code allows; a value outside that range is refused in place.
class _DaysField extends StatefulWidget {
  const _DaysField({super.key, required this.days, required this.onCommit});

  final int days;
  final ValueChanged<int> onCommit;

  @override
  State<_DaysField> createState() => _DaysFieldState();
}

class _DaysFieldState extends State<_DaysField> {
  late final _text = TextEditingController(text: '${widget.days}');
  String? _problem;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  void _commit(String value) {
    final days = int.tryParse(value.trim());
    if (days == null || days < 1 || days > 90) {
      setState(() => _problem = 'Enter a number from 1 to 90');
      return;
    }
    setState(() => _problem = null);
    widget.onCommit(days);
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.end,
    children: [
      SizedBox(
        width: 72,
        child: TextField(
          controller: _text,
          keyboardType: TextInputType.number,
          textAlign: TextAlign.end,
          onSubmitted: _commit,
        ),
      ),
      if (_problem case final problem?)
        Text(
          problem,
          style: TextStyle(
            color: context.ws.danger,
            fontSize: WsMetrics.fsSmall,
          ),
        ),
    ],
  );
}
