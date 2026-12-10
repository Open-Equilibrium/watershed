import 'package:flutter/material.dart';

import '../rust/api/host_settings.dart';
import '../session/backend.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';
import 'snooze_options.dart';

class ThreadsPane extends StatelessWidget {
  const ThreadsPane({super.key, required this.host, this.onSaved});

  final HostBackend host;
  final VoidCallback? onSaved;

  @override
  Widget build(BuildContext context) => HostSettingsPane(
    host: host,
    title: 'Threads',
    onSaved: onSaved,
    builder: (context, settings, save) {
      final days = settings.settleAfterDays;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const SettingsSectionTitle('New projects'),
          SettingRow.text(
            addProjectStartsInText,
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
          SettingRow.text(
            cloneIntoHostFoldersText,
            control: SettingSwitch(
              key: const Key('clone-into-host-folders'),
              resetLabel: 'Reset clone into host folders to default',
              onReset: settings.ghqCloneLayout
                  ? () => save(
                      const BridgeHostSettingsPatch(
                        ghqCloneLayout: false,
                        settleAfterOff: false,
                      ),
                    )
                  : null,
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
          SettingRow.text(
            snoozeOptionsText,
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
          SettingRow.text(
            resumeAfterUsageLimitsText,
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
          SettingRow.text(
            snoozeUntilLimitsResetText,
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
          SettingRow.text(
            autoSettleMergedThreadsText,
            control: SettingSwitch(
              key: const Key('auto-settle-merged'),
              resetLabel: 'Reset auto-settle on merge to default',
              onReset: settings.settleOnMerge
                  ? null
                  : () => save(
                      const BridgeHostSettingsPatch(
                        settleOnMerge: true,
                        settleAfterOff: false,
                      ),
                    ),
              value: settings.settleOnMerge,
              onChanged: (on) => save(
                BridgeHostSettingsPatch(
                  settleOnMerge: on,
                  settleAfterOff: false,
                ),
              ),
            ),
          ),
          SettingRow.text(
            autoSettleInactiveThreadsText,
            control: SettingSwitch(
              key: const Key('auto-settle-inactive'),
              resetLabel: 'Reset auto-settle to default',
              onReset: days == 7
                  ? null
                  : () => save(
                      const BridgeHostSettingsPatch(
                        settleAfterDays: 7,
                        settleAfterOff: false,
                      ),
                    ),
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
            SettingRow.text(
              daysOfInactivityBeforeAutoSettleText,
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
            SettingRow.text(
              keepThreadsWithAPrText,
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
          AdvancedFold(
            children: [
              SettingRow.text(
                threadTitleInstructionsText,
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

class LabsPane extends StatelessWidget {
  const LabsPane({super.key, required this.host});

  final HostBackend host;

  @override
  Widget build(BuildContext context) => HostSettingsPane(
    host: host,
    title: 'Labs',
    builder: (context, settings, save) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const SettingsSectionTitle('Beta'),
        SettingRow.text(
          workflowsText,
          control: SettingSwitch(
            key: const Key('workflows-enabled'),
            value: settings.workflows,
            onChanged: (on) => save(
              BridgeHostSettingsPatch(settleAfterOff: false, workflows: on),
            ),
          ),
        ),
      ],
    ),
  );
}

const workflowsText = SettingText(
  'Workflows',
  "Run multi-step workflows from files in the workflows folder of this server's T3 home. While off, nothing in that folder runs; runs wait until it is on again.",
);

const labsTexts = [workflowsText];

const addProjectStartsInText = SettingText(
  'Add project starts in',
  'Leave empty to use "~/" when the Add Project browser opens.',
);
const cloneIntoHostFoldersText = SettingText(
  'Clone into host folders',
  'Clones go to github.com/owner/repo under the folder above, like ghq.',
);
const snoozeOptionsText = SettingText(
  'Snooze options',
  'Choices in every snooze menu, listed soonest first. Weekdays mean the next one after today.',
);
const resumeAfterUsageLimitsText = SettingText(
  'Resume after usage limits',
  'Automatically resume threads when their usage limits reset. You can cancel auto-resume in each thread.',
);
const snoozeUntilLimitsResetText = SettingText(
  'Snooze until limits reset',
  'Snooze threads until their usage limits reset. Enable auto-resume to continue the agent after the reset.',
);
const autoSettleMergedThreadsText = SettingText(
  'Auto-settle merged threads',
  'Settle a thread when its pull request merges. Closed pull requests still settle automatically.',
);
const autoSettleInactiveThreadsText = SettingText(
  'Auto-settle inactive threads',
  'Sidebar threads with no activity for this long settle automatically.',
);
const daysOfInactivityBeforeAutoSettleText = SettingText(
  'Days of inactivity before auto-settle',
  'Any new activity un-settles a thread automatically.',
);
const keepThreadsWithAPrText = SettingText(
  'Keep threads with a PR',
  'Inactivity does not settle threads with a pull request. Merge and close still do.',
);
const threadTitleInstructionsText = SettingText(
  'Thread title instructions',
  'Appended to the prompt for new and regenerated thread titles.',
);

const threadsTexts = [
  addProjectStartsInText,
  cloneIntoHostFoldersText,
  snoozeOptionsText,
  resumeAfterUsageLimitsText,
  snoozeUntilLimitsResetText,
  autoSettleMergedThreadsText,
  autoSettleInactiveThreadsText,
  daysOfInactivityBeforeAutoSettleText,
  keepThreadsWithAPrText,
  threadTitleInstructionsText,
];
