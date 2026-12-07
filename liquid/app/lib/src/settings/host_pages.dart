import 'package:flutter/material.dart';

import '../rust/api/session.dart';
import '../session/backend.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';
import 'snooze_options.dart';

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
          const SettingsSectionTitle('New projects'),
          SettingRow(
            title: 'Add project starts in',
            description:
                'Leave empty to use "~/" when the Add Project browser opens.',
            control: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                SizedBox(
                  width: 240,
                  child: CommitTextField(
                    key: const Key('add-project-base-directory'),
                    value: settings.addProjectBaseDirectory,
                    hint: '~/',
                    onCommit: (directory) => save(
                      BridgeHostSettingsPatch(
                        settleAfterOff: false,
                        addProjectBaseDirectory: directory,
                      ),
                    ),
                  ),
                ),
                if (settings.addProjectBaseDirectory.isNotEmpty)
                  SettingResetIcon(
                    label: 'Reset add project base directory to default',
                    onPressed: () => save(
                      const BridgeHostSettingsPatch(
                        settleAfterOff: false,
                        addProjectBaseDirectory: '',
                      ),
                    ),
                  ),
              ],
            ),
          ),
          SettingRow(
            title: 'Clone into host folders',
            description: 'Clones go to github.com/owner/repo under the folder above, like ghq.',
            control: SettingSwitch(
              key: const Key('clone-into-host-folders'),
              value: settings.ghqCloneLayout,
              onChanged: (on) => save(
                BridgeHostSettingsPatch(
                  settleAfterOff: false,
                  ghqCloneLayout: on,
                ),
              ),
            ),
          ),
          const SettingsSectionTitle('Snooze'),
          SettingRow(
            title: 'Snooze options',
            description: 'Choices in every snooze menu, listed soonest first. Weekdays mean the next one after today.',
            control:
                sameSnoozePresets(settings.snoozePresets, defaultSnoozePresets)
                ? null
                : SettingResetIcon(
                    label: 'Reset snooze options to default',
                    onPressed: () => save(
                      BridgeHostSettingsPatch(
                        settleAfterOff: false,
                        snoozePresets: sortSnoozePresets(
                          defaultSnoozePresets,
                          DateTime.now(),
                        ),
                      ),
                    ),
                  ),
            below: SnoozeOptionsEditor(
              presets: settings.snoozePresets,
              onSave: (presets) => save(
                BridgeHostSettingsPatch(
                  settleAfterOff: false,
                  snoozePresets: presets,
                ),
              ),
            ),
          ),
          const SettingsSectionTitle('Usage limits'),
          SettingRow(
            title: 'Resume after usage limits',
            description: 'Automatically resume threads when their usage limits reset. You can cancel auto-resume in each thread.',
            control: SettingSwitch(
              key: const Key('resume-limited-threads'),
              value: settings.autoResumeLimitedThreads,
              onChanged: (on) => save(
                BridgeHostSettingsPatch(
                  settleAfterOff: false,
                  autoResumeLimitedThreads: on,
                ),
              ),
            ),
          ),
          SettingRow(
            title: 'Snooze until limits reset',
            description: 'Snooze threads until their usage limits reset. Enable auto-resume to continue the agent after the reset.',
            control: SettingSwitch(
              key: const Key('snooze-limited-threads'),
              value: settings.snoozeLimitedThreads,
              onChanged: (on) => save(
                BridgeHostSettingsPatch(
                  settleAfterOff: false,
                  snoozeLimitedThreads: on,
                ),
              ),
            ),
          ),
          const SettingsSectionTitle('Auto-settle'),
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
          _AdvancedFold(
            children: [
              SettingRow(
                title: 'Thread title instructions',
                description: 'Appended to the prompt for new and regenerated thread titles.',
                control: settings.threadTitleInstructions.isEmpty
                    ? null
                    : SettingResetIcon(
                        label: 'Reset thread title instructions to default',
                        onPressed: () => save(
                          const BridgeHostSettingsPatch(
                            settleAfterOff: false,
                            threadTitleInstructions: '',
                          ),
                        ),
                      ),
                below: CommitTextField(
                  key: const Key('thread-title-instructions'),
                  value: settings.threadTitleInstructions,
                  hint:
                      'Keep titles to a few words. Lead with the main subject.',
                  minLines: 4,
                  maxLines: 4,
                  onCommit: (text) => save(
                    BridgeHostSettingsPatch(
                      settleAfterOff: false,
                      threadTitleInstructions: text,
                    ),
                  ),
                ),
              ),
            ],
          ),
        ],
      );
    },
  );
}

/// T3 Code's Advanced fold: collapsed until opened, with its title in muted text.
class _AdvancedFold extends StatelessWidget {
  const _AdvancedFold({required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Theme(
      data: Theme.of(context).copyWith(dividerColor: Colors.transparent),
      child: ExpansionTile(
        title: Text('Advanced', style: TextStyle(color: ws.textMuted)),
        iconColor: ws.textMuted,
        collapsedIconColor: ws.textMuted,
        shape: const Border(),
        collapsedShape: const Border(),
        tilePadding: EdgeInsets.zero,
        childrenPadding: EdgeInsets.zero,
        children: children,
      ),
    );
  }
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
        const SettingsSectionTitle('Creation'),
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
