import 'package:flutter/material.dart';

import '../agent/chat_settings.dart';
import '../controls.dart';
import '../diff/diff_settings.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

/// T3 Code's Chat page: the follow-up behavior and which tool calls the Chat shows. These are T3
/// client settings, kept in Liquid's `chat.json` as T3's desktop and web clients keep their own.
class ChatPane extends StatelessWidget {
  const ChatPane({super.key, required this.settings});

  final ChatSettingsController settings;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: settings,
    builder: (context, _) {
      final chat = settings.value;
      return ClientPage(
        title: 'Chat',
        children: [
          const SettingsSectionTitle('Follow-ups'),
          SettingRow.text(
            followUpBehaviorText,
            reset: chat.followUp == FollowUp.steer
                ? null
                : SettingResetIcon(
                    label: 'Reset follow-up behavior to default',
                    onPressed: () => settings.change(
                      chat.copyWith(followUp: FollowUp.steer),
                    ),
                  ),
            control: Segments<FollowUp>(
              dense: true,
              options: const [
                (FollowUp.steer, 'Steer'),
                (FollowUp.queue, 'Queue'),
              ],
              selected: chat.followUp,
              onSelect: (followUp) =>
                  settings.change(chat.copyWith(followUp: followUp)),
            ),
          ),
          const SettingsSectionTitle('Activity'),
          SettingRow.text(
            toolCallsInChatText,
            reset: chat.toolCalls == ToolCallVisibility.showAll
                ? null
                : SettingResetIcon(
                    label: 'Reset tool calls in chat to default',
                    onPressed: () => settings.change(
                      chat.copyWith(toolCalls: ToolCallVisibility.showAll),
                    ),
                  ),
            below: Segments<ToolCallVisibility>(
              dense: true,
              options: const [
                (ToolCallVisibility.showAll, 'Show all'),
                (ToolCallVisibility.hideSuccessful, 'Hide successful'),
                (ToolCallVisibility.hideAll, 'Hide all'),
                (ToolCallVisibility.zen, 'Zen'),
              ],
              selected: chat.toolCalls,
              onSelect: (toolCalls) =>
                  settings.change(chat.copyWith(toolCalls: toolCalls)),
            ),
          ),
        ],
      );
    },
  );
}

/// T3 Code's Diffs page: the diff layout, whitespace and file state the Diff panel starts with.
/// They are T3 client settings, kept in Liquid's `diff.json`; the Diff panel's own toggles change
/// the same values.
class DiffsPane extends StatelessWidget {
  const DiffsPane({super.key, required this.settings});

  final DiffSettingsController settings;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: settings,
    builder: (context, _) {
      final diff = settings.value;
      return ClientPage(
        title: 'Diffs',
        children: [
          const SettingsSectionTitle('Diffs'),
          SettingRow.text(
            diffLayoutText,
            reset: diff.layout == DiffLayout.stacked
                ? null
                : SettingResetIcon(
                    label: 'Reset diff layout to default',
                    onPressed: () => settings.change(
                      diff.copyWith(layout: DiffLayout.stacked),
                    ),
                  ),
            below: Segments<DiffLayout>(
              dense: true,
              options: const [
                (DiffLayout.stacked, 'Stacked'),
                (DiffLayout.split, 'Split'),
              ],
              selected: diff.layout,
              onSelect: (layout) =>
                  settings.change(diff.copyWith(layout: layout)),
            ),
          ),
          SettingRow.text(
            hideWhitespaceChangesText,
            control: SettingSwitch(
              value: diff.hideWhitespace,
              resetLabel: 'Reset diff whitespace changes to default',
              onReset: diff.hideWhitespace
                  ? () => settings.change(diff.copyWith(hideWhitespace: false))
                  : null,
              onChanged: (on) =>
                  settings.change(diff.copyWith(hideWhitespace: on)),
            ),
          ),
          SettingRow.text(
            defaultDiffFileStateText,
            reset: diff.filesCollapsed
                ? SettingResetIcon(
                    label: 'Reset default diff file state to default',
                    onPressed: () =>
                        settings.change(diff.copyWith(filesCollapsed: false)),
                  )
                : null,
            below: Segments<bool>(
              dense: true,
              options: const [(false, 'Expanded'), (true, 'Collapsed')],
              selected: diff.filesCollapsed,
              onSelect: (collapsed) =>
                  settings.change(diff.copyWith(filesCollapsed: collapsed)),
            ),
          ),
        ],
      );
    },
  );
}

/// A settings page: its title, then its rows, in the padding every settings page shares.
class ClientPage extends StatelessWidget {
  const ClientPage({super.key, required this.title, required this.children});

  final String title;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    padding: const EdgeInsets.fromLTRB(
      WsMetrics.space6,
      WsMetrics.space5,
      WsMetrics.space6,
      WsMetrics.space5,
    ),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          title,
          style: Theme.of(context).textTheme.titleMedium
              ?.copyWith(fontWeight: WsMetrics.fwSemibold),
        ),
        const SizedBox(height: WsMetrics.space5),
        ...children,
      ],
    ),
  );
}

const followUpBehaviorText = SettingText(
  'Follow-up behavior',
  'Queue follow-ups while the agent runs or steer the current run. The other key does the opposite for one message.',
);
const toolCallsInChatText = SettingText(
  'Tool calls in chat',
  'Hide the commands, edits, and searches agents run. Hide successful keeps failures. Zen shows only final answers. Approvals, questions, and errors always show.',
);
const diffLayoutText = SettingText(
  'Diff layout',
  'Show diffs stacked or side by side. The toggle in the diff toolbar changes this too.',
);
const hideWhitespaceChangesText = SettingText(
  'Hide whitespace changes',
  'Set whether the diff panel ignores whitespace-only edits by default.',
);
const defaultDiffFileStateText = SettingText(
  'Default diff file state',
  'Start with files expanded or collapsed when opening diffs.',
);

/// The settings of this page that the Settings search finds.
const chatTexts = [followUpBehaviorText, toolCallsInChatText];

/// The settings of this page that the Settings search finds.
const diffsTexts = [
  diffLayoutText,
  hideWhitespaceChangesText,
  defaultDiffFileStateText,
];
