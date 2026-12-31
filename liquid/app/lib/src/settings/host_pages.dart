import 'package:flutter/material.dart';

import '../rust/api/host_settings.dart';
import '../session/backend.dart';
import 'host_model_row.dart';
import 'host_setting_list.dart';
import 'snooze_options.dart';

class const ThreadsPane({
  super.key,
  required final HostBackend host,
  final VoidCallback? onSaved,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => HostSettingsPane(
    host: host,
    title: 'Threads',
    onSaved: onSaved,
    groups: threadSettings(host),
  );
}

class const LabsPane({super.key, required final HostBackend host})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      HostSettingsPane(host: host, title: 'Labs', groups: labSettings);
}

final labSettings = <HostSettingGroup>[
  .new('Beta', [
    .toggle(
      'Workflows',
      "Run multi-step workflows from files in the workflows folder of this server's T3 home. While off, nothing in that folder runs; runs wait until it is on again.",
      key: const Key('workflows-enabled'),
      read: (settings) => settings.workflows,
      write: (_, on) => .new(workflows: on),
    ),
  ]),
];

List<HostSettingGroup> threadSettings([HostBackend? host]) => [
  .new('New threads', [
    .new(
      fallbackModelText,
      (_, _) => HostModelRow(host: host!, model: .fallback),
    ),
  ]),
  .new('New projects', [
    .words(
      'Add project starts in',
      'Leave empty to use "~/" when the Add Project browser opens.',
      key: const Key('add-project-base-directory'),
      read: (settings) => settings.addProjectBaseDirectory,
      write: (_, folder) => .new(addProjectBaseDirectory: folder),
      hint: '~/',
    ),
    .toggle(
      'Clone into host folders',
      'Clones go to github.com/owner/repo under the folder above, like ghq.',
      key: const Key('clone-into-host-folders'),
      read: (settings) => settings.ghqCloneLayout,
      write: (_, on) => .new(ghqCloneLayout: on),
    ),
  ]),
  .new('Snooze', [
    .of(
      'Snooze options',
      'Choices in every snooze menu, listed soonest first. Weekdays mean the next one after today.',
      read: (settings) => settings.snoozePresets,
      write: (_, presets) =>
          .new(snoozePresets: sortSnoozePresets(presets, .now())),
      wide: true,
      control: (_, presets, save) =>
          SnoozeOptionsEditor(presets: presets, onSave: save),
    ),
  ]),
  .new('Usage limits', [
    .toggle(
      'Resume after usage limits',
      'Automatically resume threads when their usage limits reset. You can cancel auto-resume in each thread.',
      key: const Key('resume-limited-threads'),
      read: (settings) => settings.autoResumeLimitedThreads,
      write: (_, on) => .new(autoResumeLimitedThreads: on),
    ),
    .toggle(
      'Snooze until limits reset',
      'Snooze threads until their usage limits reset. Enable auto-resume to continue the agent after the reset.',
      key: const Key('snooze-limited-threads'),
      read: (settings) => settings.snoozeLimitedThreads,
      write: (_, on) => .new(snoozeLimitedThreads: on),
    ),
  ]),
  .new('Auto-settle', [
    .toggle(
      'Auto-settle merged threads',
      'Settle a thread when its pull request merges. Closed pull requests still settle automatically.',
      key: const Key('auto-settle-merged'),
      read: (settings) => settings.settleOnMerge,
      write: (_, on) => .new(settleOnMerge: on),
    ),
    .toggle(
      'Auto-settle inactive threads',
      'Sidebar threads with no activity for this long settle automatically.',
      key: const Key('auto-settle-inactive'),
      read: _settles,
      write: (_, on) => on
          ? .new(settleAfterDays: hostSettingDefaults.settleAfterDays)
          : const .new(settleAfterOff: true),
    ),
    .number(
      'Days of inactivity before auto-settle',
      'Any new activity un-settles a thread automatically.',
      key: const Key('auto-settle-days'),
      shown: _settles,
      read: (settings) => settings.settleAfterDays!,
      write: (_, days) => .new(settleAfterDays: days),
      min: 1,
      max: 90,
    ),
    .toggle(
      'Keep threads with a PR',
      'Inactivity does not settle threads with a pull request. Merge and close still do.',
      key: const Key('keep-pull-requests'),
      shown: _settles,
      read: (settings) => settings.keepPullRequests,
      write: (_, on) => .new(keepPullRequests: on),
    ),
  ]),
  .new('Composer', [
    .toggle(
      'Suggest next prompt',
      'Show a predicted next message in the empty composer after a turn, for providers that support it. Tab uses it. Each is an extra cached request on your plan. Open threads may need a restart to pick up a change.',
      key: const Key('suggest-prompts'),
      read: (settings) => settings.suggestPrompts,
      write: (_, on) => .new(suggestPrompts: on),
    ),
  ]),
  .new('Background', [
    .toggle(
      'Continue threads after restarts',
      'Automatically resume interrupted threads after an update, crash, or restart of this agent host.',
      key: const Key('continue-after-restarts'),
      read: (settings) => settings.continueAfterRestarts,
      write: (_, on) => .new(continueAfterRestarts: on),
    ),
    .toggle(
      'Keep awake while agents work',
      'Stop this agent host from going to sleep while agents are working, and let it sleep once they finish. Closing a laptop lid still puts it to sleep.',
      key: const Key('keep-awake'),
      read: (settings) => settings.keepAwake,
      write: (_, on) => .new(keepAwake: on),
    ),
  ]),
  .new('Advanced', folded: true, [
    .words(
      'Thread title instructions',
      'Appended to the prompt for new and regenerated thread titles.',
      key: const Key('thread-title-instructions'),
      read: (settings) => settings.threadTitleInstructions,
      write: (_, words) => .new(threadTitleInstructions: words),
      hint: 'Keep titles to a few words. Lead with the main subject.',
      lines: 4,
    ),
  ]),
];

bool _settles(BridgeHostSettings settings) => settings.settleAfterDays != null;
