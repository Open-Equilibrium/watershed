import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/browser_rows.dart';
import '../agent/chat_settings.dart';
import '../agent/model_picker.dart' show ModelMenu;
import '../diff/diff_settings.dart';
import '../notifications/notification_settings.dart';
import '../session/session_state.dart';
import 'saved_settings_pane.dart';
import 'setting_list.dart';

class const ChatPane({
  super.key,
  required final ChatSettingsController settings,
  final SessionState? state,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SavedSettingsPane(
    title: 'Chat',
    settings: settings,
    standard: const ChatSettings(),
    groups: chatSettings(settings, state),
  );
}

List<SettingGroup<ChatSettings, ChatSettings>> chatSettings([
  ChatSettingsController? settings,
  SessionState? state,
]) => [
  .new('New threads', [
    .of(
      'Model',
      'The model new threads start with. Unset keeps the model you last chose.',
      shown: (_) => state != null,
      read: (chat) => chat.newThreadModel,
      write: (chat, model) => chat.copyWith(newThreadModel: () => model),
      wide: true,
      control: (_, model, save) {
        final SessionState(:thread) = state!;
        return ListenableBuilder(
          listenable: .merge([thread.providers, thread.favorites]),
          builder: (context, _) => ModelMenu(
            providers: thread.providers.value,
            favorites: thread.favorites.value,
            choice: model,
            onChanged: save,
            onFavorite: (model) => unawaited(thread.toggleFavorite(model)),
          ),
        );
      },
    ),
  ]),
  .new('Composer', [
    .toggle(
      'Rich text composer',
      'Show formatted Markdown as you type.',
      read: (chat) => chat.richTextComposer,
      write: (chat, on) => chat.copyWith(richTextComposer: on),
    ),
    .toggle(
      'Resize image attachments',
      'Scale attached images to at most 2000px on the longest edge. Turn off to keep original dimensions up to 10 MB; some providers reject oversized images in long threads. Saved on this device.',
      read: (chat) => chat.resizeImages,
      write: (chat, on) => chat.copyWith(resizeImages: on),
    ),
  ]),
  .new('Follow-ups', [
    .choice(
      'Follow-up behavior',
      'Queue follow-ups while the agent runs or steer the current run. The other key does the opposite for one message.',
      options: const [(FollowUp.steer, 'Steer'), (FollowUp.queue, 'Queue')],
      read: (chat) => chat.followUp,
      write: (chat, followUp) => chat.copyWith(followUp: followUp),
      wide: false,
    ),
  ]),
  .new('Opening threads', [
    .toggle(
      'Open threads at your last message',
      'Show your last message at the top with the reply below it, instead of jumping to the end.',
      read: (chat) => chat.openAtLastMessage,
      write: (chat, on) => chat.copyWith(openAtLastMessage: on),
    ),
  ]),
  .new('Subagents and side chats', [
    .choice(
      'Open subagents and side chats in',
      'Where a click opens a subagent or a side chat. ⌘-click or middle-click opens it in the other place instead.',
      options: const [
        (SideThreadPlace.panel, 'Side panel'),
        (SideThreadPlace.main, 'Main view'),
      ],
      read: (chat) => chat.sideThreads,
      write: (chat, place) => chat.copyWith(sideThreads: place),
      wide: false,
    ),
  ]),
  .new('Activity', [
    .choice(
      'Tool calls in chat',
      'Hide the commands, edits, and searches agents run. Hide successful keeps failures and stopped calls. Zen shows only final answers. Approvals, questions, and errors always show.',
      options: const [
        (ToolCallVisibility.showAll, 'Show all'),
        (ToolCallVisibility.hideSuccessful, 'Hide successful'),
        (ToolCallVisibility.hideAll, 'Hide all'),
        (ToolCallVisibility.zen, 'Zen'),
      ],
      read: (chat) => chat.toolCalls,
      write: (chat, toolCalls) => chat.copyWith(toolCalls: toolCalls),
    ),
  ]),
  .new('Confirmations', [
    .toggle(
      'Archive confirmation',
      'Ask before archiving a thread.',
      key: const Key('confirm-archive'),
      read: (chat) => chat.confirmArchive,
      write: (chat, on) => chat.copyWith(confirmArchive: on),
    ),
    .toggle(
      'Delete confirmation',
      'Ask before deleting a thread and its chat history. Without it, the thread’s worktree is kept.',
      read: (chat) => chat.confirmDelete,
      write: (chat, on) => chat.copyWith(confirmDelete: on),
    ),
    .toggle(
      'Terminal close confirmation',
      'Ask before closing terminals and stopping their running processes.',
      read: (chat) => chat.confirmTerminalClose,
      write: (chat, on) => chat.copyWith(confirmTerminalClose: on),
    ),
  ]),
  .new('Browser', [
    ...browserSettings,
    .toggle(
      'Auto-show floating preview',
      'Show the floating preview when an agent opens a browser unless the agent says otherwise, and when you close the right panel.',
      key: const Key('auto-show-preview'),
      read: (chat) => chat.autoShowFloatingPreview,
      write: (chat, on) => chat.copyWith(autoShowFloatingPreview: on),
    ),
  ]),
];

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

  Future<bool> _save(NotificationSettings next) async {
    final NotificationsSection(:settings) = widget;
    if (next.mode == settings.value.mode) return settings.change(next);
    if (_asking) return false;
    _asking = true;
    setState(() => _refusal = null);
    final refusal = await settings.choose(next.mode);
    _asking = false;
    if (mounted) setState(() => _refusal = refusal);
    return refusal == null;
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.settings,
    builder: (context, _) =>
        notificationSettings(_refusal)
            .column(widget.settings.value, const NotificationSettings(), _save),
  );
}

List<SettingGroup<NotificationSettings, NotificationSettings>>
notificationSettings([String? refusal]) => [
  .new('Notifications', [
    .choice(
      'Thread notifications',
      'System alerts when a thread finishes, fails, or needs input or approval. Applies to this device while Liquid is open.',
      options: [for (final mode in NotificationMode.values) (mode, mode.label)],
      read: (settings) => settings.mode,
      write: (settings, mode) => settings.copyWith(mode: mode),
      says: (_) => refusal,
    ),
    .toggle(
      'In-app notifications',
      'Show a notice when another thread finishes, fails, or needs input or approval while this app has focus.',
      read: (settings) => settings.inApp,
      write: (settings, on) => settings.copyWith(inApp: on),
    ),
  ]),
];

class const DiffsPane({
  super.key,
  required final DiffSettingsController settings,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SavedSettingsPane(
    title: 'Diffs',
    settings: settings,
    standard: const DiffSettings(),
    groups: diffSettings,
  );
}

final diffSettings = <SettingGroup<DiffSettings, DiffSettings>>[
  .new('Diffs', [
    .choice(
      'Diff layout',
      'Show diffs stacked or side by side. The toggle in the diff toolbar changes this too.',
      options: const [
        (DiffLayout.stacked, 'Stacked'),
        (DiffLayout.split, 'Split'),
      ],
      read: (diff) => diff.layout,
      write: (diff, layout) => diff.copyWith(layout: layout),
    ),
    .toggle(
      'Hide whitespace changes',
      'Set whether the diff panel ignores whitespace-only edits by default.',
      read: (diff) => diff.hideWhitespace,
      write: (diff, on) => diff.copyWith(hideWhitespace: on),
    ),
    .choice(
      'Default diff file state',
      'Start with files expanded or collapsed when opening diffs.',
      options: const [(false, 'Expanded'), (true, 'Collapsed')],
      read: (diff) => diff.filesCollapsed,
      write: (diff, collapsed) => diff.copyWith(filesCollapsed: collapsed),
    ),
  ]),
];
