import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../diff/diff_settings.dart';
import '../listening.dart';
import '../owned_subtree.dart';
import '../rust/api/conversation.dart';
import '../rust/api/session.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_cards.dart';
import 'beside_chat.dart';
import 'chat_settings.dart';
import 'subagent_pane.dart';
import 'thread_beside.dart';

class SideChat extends ThreadBeside {
  SideChat(SessionState main, this.conversation, VoidCallback done)
    : super(main, main.loadThreads, done) {
    main.startingSideChats.addListener(sync);
  }

  @override
  final BridgeConversationThread conversation;

  ThreadKey get key =>
      (environment: conversation.environment, thread: conversation.thread);

  @override
  bool get loading =>
      main.startingSideChats.value.contains(conversation.thread);

  @override
  void close() {
    main.startingSideChats.removeListener(sync);
    super.close();
  }
}

String sideChatTitle(HostThread? listed, {bool subagent = false}) {
  final title = listed?.thread.title ?? '';
  return title.isNotEmpty
      ? title
      : subagent
      ? newSubagent
      : newSideChat;
}

String? sideChatStatus(HostThread? listed) => switch (listed?.thread.state) {
  BridgeThreadState.pendingApproval => 'needs approval',
  BridgeThreadState.awaitingInput ||
  BridgeThreadState.needsYou => 'needs input',
  _ => (listed?.thread.running ?? false) ? 'running' : null,
};

class SideChatIcon extends StatelessWidget {
  const SideChatIcon(
    this.listed, {
    super.key,
    required this.color,
    this.subagent = false,
  });

  final HostThread? listed;
  final bool subagent;
  final Color color;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final status = sideChatStatus(listed);
    final icon = Icon(
      subagent ? LucideIcons.bot : LucideIcons.messagesSquare,
      size: WsMetrics.iconSm,
      color: color,
    );
    if (status == null) return icon;
    return Stack(
      clipBehavior: Clip.none,
      children: [
        icon,
        Positioned(
          top: -2,
          right: -2,
          child: Container(
            width: 6,
            height: 6,
            decoration: BoxDecoration(
              shape: BoxShape.circle,
              color: status == 'running' ? ws.textMuted : ws.accent,
            ),
          ),
        ),
      ],
    );
  }
}

class SideChatPane extends StatefulWidget {
  const SideChatPane({
    super.key,
    required this.side,
    required this.composerFocus,
    required this.takesFocus,
    required this.diffSettings,
    required this.onOpenDiff,
    required this.onRun,
    required this.onOpenTerminal,
    required this.onClose,
    this.subagent = false,
    this.onBack,
    this.cards,
    this.chatSettings,
    this.openCode,
  });

  final SideChat side;
  final FocusNode composerFocus;
  final ValueGetter<bool> takesFocus;
  final DiffSettingsController diffSettings;
  final ValueChanged<int> onOpenDiff;
  final ValueChanged<String> onRun;
  final ValueChanged<String> onOpenTerminal;
  final VoidCallback onClose;
  final bool subagent;
  final VoidCallback? onBack;
  final AgentCards? cards;
  final ChatSettingsController? chatSettings;
  final ValueChanged<String>? openCode;

  @override
  State<SideChatPane> createState() => _SideChatPaneState();
}

class _SideChatPaneState extends State<SideChatPane> with Listening {
  final _finding = ValueNotifier(false);
  final _focus = FocusNode(debugLabel: 'side chat', canRequestFocus: false);

  SideChat get _side => widget.side;

  @override
  void initState() {
    super.initState();
    listen(_side.main.recent, _rebuild);
    afterBuild(() {
      listen(_side, _changed);
      _side.show(this, visible: true);
    });
  }

  @override
  void dispose() {
    super.dispose();
    _side.leave(this);
    _finding.dispose();
    _focus.dispose();
  }

  void _rebuild() => setState(() {});

  String get _what => widget.subagent ? 'subagent' : 'side chat';

  void _changed() {
    _rebuild();
    if (_side.place != ConversationPlace.shown) return;
    afterBuild(() {
      if (widget.composerFocus.context == null || !widget.takesFocus()) return;
      widget.composerFocus.requestFocus();
    });
  }

  void _addToChat() {
    final added = _side.main.thread.intent.threads;
    final at = _side.conversation;
    added.value = [
      for (final thread in added.value)
        if (thread.thread != at.thread) thread,
      BridgeThreadReference(
        environment: at.environment,
        thread: at.thread,
        title: sideChatTitle(_side.listed),
      ),
    ];
  }

  void _delete() {
    final listed = _side.listed;
    if (listed == null) return;
    unawaited(
      showOwnedDialog<void>(
        context: context,
        builder: (context) => DangerDialog(
          title: 'Delete side chat "${sideChatTitle(listed)}"?',
          action: 'Delete',
          onConfirm: () =>
              unawaited(_side.main.delete(listed, worktree: false)),
          children: [
            Text(
              'This permanently clears its conversation history.',
              style: DangerDialog.text(context),
            ),
          ],
        ),
      ),
    );
  }

  Widget _header(SessionState? session) {
    final ws = context.ws;
    final title = sideChatTitle(_side.listed);
    Widget add(bool asked) => GhostButton(
      label: 'Add to chat',
      onPressed: asked ? _addToChat : () {},
    );
    return Container(
      height: WsMetrics.rowHeader,
      padding: const EdgeInsetsDirectional.only(
        start: WsMetrics.space4,
        end: WsMetrics.space1,
      ),
      decoration: ruledBox(ws),
      child: Row(
        spacing: WsMetrics.space1,
        children: [
          Expanded(
            child: Text(
              title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: compactStyle(ws.text),
            ),
          ),
          ListenableBuilder(
            listenable: Listenable.merge([session?.thread.turns]),
            builder: (context, _) {
              final asked = session?.thread.turns.value.isNotEmpty ?? false;
              return Tooltip(
                message: asked
                    ? "Adds this side chat to the main thread's next message."
                    : 'Available after the first message.',
                child: Semantics(enabled: asked, child: add(asked)),
              );
            },
          ),
          LiquidIconButton(
            icon: LucideIcons.trash,
            tooltip: 'Delete side chat',
            onPressed: _side.listed == null ? null : _delete,
            disabledReason: 'The side chat is not loaded yet.',
          ),
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Close side chat',
            onPressed: widget.onClose,
          ),
        ],
      ),
    );
  }

  Widget _state(String text, {String? action, VoidCallback? onAction}) =>
      Center(
        child: Padding(
          padding: const EdgeInsets.all(WsMetrics.space6),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            spacing: WsMetrics.space3,
            children: [
              Text(
                text,
                textAlign: TextAlign.center,
                style: uiStyle(context.ws.textMuted),
              ),
              if (action != null && onAction != null)
                SecondaryButton(label: action, onPressed: onAction),
            ],
          ),
        ),
      );

  Widget _body(SessionState? session) => switch (_side.place) {
    ConversationPlace.shown when session != null => CallbackShortcuts(
      bindings: Keymap.of(context)
          .bind({Command.findInThread: () => _finding.value = true}),
      child: BesideChat(
        session: session,
        composerFocus: widget.composerFocus,
        finding: _finding,
        shown: () => _focus.hasFocus,
        diffSettings: widget.diffSettings,
        onOpenDiff: widget.onOpenDiff,
        onRun: widget.onRun,
        onOpenTerminal: widget.onOpenTerminal,
        cards: widget.cards,
        chatSettings: widget.chatSettings,
        openCode: widget.openCode,
      ),
    ),
    ConversationPlace.shown ||
    ConversationPlace.loading => const Center(child: LoadingRow()),
    ConversationPlace.failed => _state(
      'Could not load this thread',
      action: 'Try again',
      onAction: _side.retry,
    ),
    ConversationPlace.archived => _state('This $_what is archived.'),
    ConversationPlace.deleted => _state(
      widget.subagent
          ? 'This thread is no longer available.'
          : 'This side chat was deleted.',
    ),
    ConversationPlace.offline || ConversationPlace.unlinked => _state(
      'Liquid cannot reach the agent host of this $_what. '
              '${_side.hostProblem ?? ''}'
          .trim(),
    ),
  };

  @override
  Widget build(BuildContext context) {
    final session = _side.session;
    return Focus(
      focusNode: _focus,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          widget.subagent
              ? SubagentPaneHeader(
                  side: _side,
                  onBack: widget.onBack,
                  onClose: widget.onClose,
                )
              : _header(session),
          Expanded(child: _body(session)),
        ],
      ),
    );
  }
}
