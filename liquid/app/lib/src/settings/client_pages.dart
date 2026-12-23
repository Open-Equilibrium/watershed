import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/browser_profiles_row.dart';
import '../agent/browser_rows.dart';
import '../agent/chat_settings.dart';
import '../agent/model_picker.dart' show ModelMenu;
import '../agent/permissions_menu.dart' show permissionsText;
import '../controls.dart';
import '../diff/diff_settings.dart';
import '../notifications/notification_settings.dart';
import '../rust/api/session.dart';
import '../session/session_state.dart';
import 'host_settings_pane.dart';

SettingRow _choice<T>(
  SettingText text, {
  required T value,
  required T defaultValue,
  required String resetLabel,
  required List<(T, String)> options,
  required ValueChanged<T> onChanged,
  bool inline = false,
}) {
  final control = Segments<T>(
    dense: true,
    options: options,
    selected: value,
    onSelect: onChanged,
  );
  return .text(
    text,
    reset: value == defaultValue
        ? null
        : SettingResetIcon(
            label: resetLabel,
            onPressed: () => onChanged(defaultValue),
          ),
    control: inline ? control : null,
    below: inline ? null : control,
  );
}

class const ChatPane({
  super.key,
  required final ChatSettingsController settings,
  final SessionState? state,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: settings,
    builder: (context, _) {
      final chat = settings.value;
      final threads = state;
      return SettingsPane(
        title: 'Chat',
        children: [
          if (threads != null) ...[
            const SettingsSectionTitle('New threads'),
            SettingRow.text(
              newThreadModelText,
              reset: chat.newThreadModel == null
                  ? null
                  : SettingResetIcon(
                      label: 'Reset model for new threads to default',
                      onPressed: () => settings.change(
                        chat.copyWith(newThreadModel: () => null),
                      ),
                    ),
              below: ListenableBuilder(
                listenable: .merge([
                  threads.thread.providers,
                  threads.thread.favorites,
                ]),
                builder: (context, _) => ModelMenu(
                  providers: threads.thread.providers.value,
                  favorites: threads.thread.favorites.value,
                  choice: chat.newThreadModel,
                  onChanged: (next) => settings.change(
                    chat.copyWith(newThreadModel: () => next),
                  ),
                  onFavorite: (model) =>
                      unawaited(threads.thread.toggleFavorite(model)),
                ),
              ),
            ),
            _choice(
              newThreadPermissionsText,
              value: chat.newThreadPermissions,
              defaultValue: null,
              resetLabel: 'Reset permissions for new threads to default',
              options: <(BridgePermissions?, String)>[
                (null, 'Default'),
                for (final mode in BridgePermissions.values)
                  (mode, permissionsText(mode).$1),
              ],
              onChanged: (mode) => settings.change(
                chat.copyWith(newThreadPermissions: () => mode),
              ),
            ),
          ],
          const SettingsSectionTitle('Composer'),
          switchSetting(
            richTextComposerText,
            value: chat.richTextComposer,
            resetLabel: 'Reset rich text composer to default',
            defaultValue: true,
            onChanged: (on) =>
                settings.change(chat.copyWith(richTextComposer: on)),
          ),
          switchSetting(
            resizeImagesText,
            value: chat.resizeImages,
            resetLabel: 'Reset resize image attachments to default',
            defaultValue: true,
            onChanged: (on) => settings.change(chat.copyWith(resizeImages: on)),
          ),
          const SettingsSectionTitle('Follow-ups'),
          _choice(
            followUpBehaviorText,
            value: chat.followUp,
            defaultValue: FollowUp.steer,
            resetLabel: 'Reset follow-up behavior to default',
            options: const [
              (FollowUp.steer, 'Steer'),
              (FollowUp.queue, 'Queue'),
            ],
            onChanged: (followUp) =>
                settings.change(chat.copyWith(followUp: followUp)),
            inline: true,
          ),
          const SettingsSectionTitle('Opening threads'),
          switchSetting(
            openAtLastMessageText,
            value: chat.openAtLastMessage,
            resetLabel: 'Reset open threads at your last message to default',
            defaultValue: false,
            onChanged: (on) =>
                settings.change(chat.copyWith(openAtLastMessage: on)),
          ),
          const SettingsSectionTitle('Subagents and side chats'),
          _choice(
            sideThreadsText,
            value: chat.sideThreads,
            defaultValue: SideThreadPlace.panel,
            resetLabel: 'Reset where subagents and side chats open to default',
            options: const [
              (SideThreadPlace.panel, 'Side panel'),
              (SideThreadPlace.main, 'Main view'),
            ],
            onChanged: (place) =>
                settings.change(chat.copyWith(sideThreads: place)),
            inline: true,
          ),
          const SettingsSectionTitle('Activity'),
          _choice(
            toolCallsInChatText,
            value: chat.toolCalls,
            defaultValue: ToolCallVisibility.showAll,
            resetLabel: 'Reset tool calls in chat to default',
            options: const [
              (ToolCallVisibility.showAll, 'Show all'),
              (ToolCallVisibility.hideSuccessful, 'Hide successful'),
              (ToolCallVisibility.hideAll, 'Hide all'),
              (ToolCallVisibility.zen, 'Zen'),
            ],
            onChanged: (toolCalls) =>
                settings.change(chat.copyWith(toolCalls: toolCalls)),
          ),
          const SettingsSectionTitle('Confirmations'),
          switchSetting(
            confirmArchiveText,
            key: const Key('confirm-archive'),
            value: chat.confirmArchive,
            resetLabel: 'Reset archive confirmation to default',
            defaultValue: false,
            onChanged: (on) =>
                settings.change(chat.copyWith(confirmArchive: on)),
          ),
          switchSetting(
            confirmDeleteText,
            value: chat.confirmDelete,
            resetLabel: 'Reset delete confirmation to default',
            defaultValue: true,
            onChanged: (on) =>
                settings.change(chat.copyWith(confirmDelete: on)),
          ),
          switchSetting(
            confirmTerminalCloseText,
            value: chat.confirmTerminalClose,
            resetLabel: 'Reset terminal close confirmation to default',
            defaultValue: true,
            onChanged: (on) =>
                settings.change(chat.copyWith(confirmTerminalClose: on)),
          ),
          const SettingsSectionTitle('Browser'),
          BrowserProfilesRow(
            settings: settings,
            tell: (level, text) => state?.notify(level, text),
          ),
          ...browserRows(
            chat.browser,
            (browser) => settings.change(chat.copyWith(browser: browser)),
          ),
          switchSetting(
            autoShowFloatingPreviewText,
            key: const Key('auto-show-preview'),
            value: chat.autoShowFloatingPreview,
            resetLabel: 'Reset auto-show floating preview to default',
            defaultValue: true,
            onChanged: (on) =>
                settings.change(chat.copyWith(autoShowFloatingPreview: on)),
          ),
        ],
      );
    },
  );
}

class const NotificationsSection({
  super.key,
  required final NotificationSettingsController settings,
}) extends StatefulWidget {
  @override
  State<NotificationsSection> createState() => _NotificationsSectionState();
}

class _NotificationsSectionState() extends State<NotificationsSection> {
  String? _refusal;
  var _asking = false;

  Future<void> _choose(NotificationMode mode) async {
    if (_asking) return;
    _asking = true;
    setState(() => _refusal = null);
    final refusal = await widget.settings.choose(mode);
    _asking = false;
    if (mounted) setState(() => _refusal = refusal);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.settings,
    builder: (context, _) {
      final settings = widget.settings.value;
      return Column(
        crossAxisAlignment: .stretch,
        children: [
          const SettingsSectionTitle('Notifications'),
          _choice(
            switch (_refusal) {
              null => threadNotificationsText,
              final refusal => SettingText(
                threadNotificationsText.title,
                refusal,
              ),
            },
            value: settings.mode,
            defaultValue: NotificationMode.off,
            resetLabel: 'Reset thread notifications to default',
            options: [
              for (final mode in NotificationMode.values) (mode, mode.label),
            ],
            onChanged: (mode) => unawaited(_choose(mode)),
          ),
          switchSetting(
            inAppNotificationsText,
            value: settings.inApp,
            resetLabel: 'Reset in-app notifications to default',
            defaultValue: false,
            onChanged: (on) =>
                widget.settings.change(settings.copyWith(inApp: on)),
          ),
        ],
      );
    },
  );
}

class const DiffsPane({
  super.key,
  required final DiffSettingsController settings,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: settings,
    builder: (context, _) {
      final diff = settings.value;
      return SettingsPane(
        title: 'Diffs',
        children: [
          const SettingsSectionTitle('Diffs'),
          _choice(
            diffLayoutText,
            value: diff.layout,
            defaultValue: DiffLayout.stacked,
            resetLabel: 'Reset diff layout to default',
            options: const [
              (DiffLayout.stacked, 'Stacked'),
              (DiffLayout.split, 'Split'),
            ],
            onChanged: (layout) =>
                settings.change(diff.copyWith(layout: layout)),
          ),
          switchSetting(
            hideWhitespaceChangesText,
            value: diff.hideWhitespace,
            resetLabel: 'Reset diff whitespace changes to default',
            defaultValue: false,
            onChanged: (on) =>
                settings.change(diff.copyWith(hideWhitespace: on)),
          ),
          _choice(
            defaultDiffFileStateText,
            value: diff.filesCollapsed,
            defaultValue: false,
            resetLabel: 'Reset default diff file state to default',
            options: const [(false, 'Expanded'), (true, 'Collapsed')],
            onChanged: (collapsed) =>
                settings.change(diff.copyWith(filesCollapsed: collapsed)),
          ),
        ],
      );
    },
  );
}

const threadNotificationsText = SettingText(
  'Thread notifications',
  'System alerts when a thread finishes, fails, or needs input or approval. Applies to this device while Liquid is open.',
);
const inAppNotificationsText = SettingText(
  'In-app notifications',
  'Show a notice when another thread finishes, fails, or needs input or approval while this app has focus.',
);
const notificationsTexts = [threadNotificationsText, inAppNotificationsText];

const followUpBehaviorText = SettingText(
  'Follow-up behavior',
  'Queue follow-ups while the agent runs or steer the current run. The other key does the opposite for one message.',
);
const toolCallsInChatText = SettingText(
  'Tool calls in chat',
  'Hide the commands, edits, and searches agents run. Hide successful keeps failures and stopped calls. Zen shows only final answers. Approvals, questions, and errors always show.',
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

const newThreadModelText = SettingText(
  'Model',
  'The model new threads start with. Unset keeps the model you last chose.',
);
const newThreadPermissionsText = SettingText(
  'Permissions',
  'The permissions new threads start with. Unset uses Full access in a project and Supervised without one.',
);

const richTextComposerText = SettingText(
  'Rich text composer',
  'Show formatted Markdown as you type.',
);
const resizeImagesText = SettingText(
  'Resize image attachments',
  'Scale attached images to at most 2000px on the longest edge. Turn off to keep original dimensions up to 10 MB; some providers reject oversized images in long threads. Saved on this device.',
);
const openAtLastMessageText = SettingText(
  'Open threads at your last message',
  'Show your last message at the top with the reply below it, instead of jumping to the end.',
);
const sideThreadsText = SettingText(
  'Open subagents and side chats in',
  'Where a click opens a subagent or a side chat. ⌘-click or middle-click opens it in the other place instead.',
);
const confirmArchiveText = SettingText(
  'Archive confirmation',
  'Ask before archiving a thread.',
);
const confirmDeleteText = SettingText(
  'Delete confirmation',
  'Ask before deleting a thread and its chat history. Without it, the thread’s worktree is kept.',
);
const confirmTerminalCloseText = SettingText(
  'Terminal close confirmation',
  'Ask before closing terminals and stopping their running processes.',
);

const autoShowFloatingPreviewText = SettingText(
  'Auto-show floating preview',
  'Show the floating preview when an agent opens a browser unless the agent says otherwise, and when you close the right panel.',
);

const chatTexts = [
  newThreadModelText,
  newThreadPermissionsText,
  richTextComposerText,
  resizeImagesText,
  followUpBehaviorText,
  openAtLastMessageText,
  sideThreadsText,
  toolCallsInChatText,
  confirmArchiveText,
  confirmDeleteText,
  confirmTerminalCloseText,
  browserProfilesText,
  ...browserTexts,
  autoShowFloatingPreviewText,
];

const diffsTexts = [
  diffLayoutText,
  hideWhitespaceChangesText,
  defaultDiffFileStateText,
];
