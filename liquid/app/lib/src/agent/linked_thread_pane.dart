import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../diff/diff_settings.dart';
import '../rust/api/linked_thread.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/chat_code.dart';
import 'chat_settings.dart';
import 'chat_view.dart';
import 'notice_box.dart';
import 'subagent_pane.dart';

typedef _Failed = ({String title, String detail, bool retryable});

_Failed _failed(BridgeLinkedThreadFailure failure, String label, String via) {
  final text = failure.message;
  return switch (failure.problem) {
    BridgeLinkedThreadProblem.disabled => (
      title: 'Linked environments is off on $via',
      detail: text,
      retryable: false,
    ),
    BridgeLinkedThreadProblem.unknownLink => (
      title: '$via is no longer linked to $label',
      detail:
          "Link it again in $via's Settings → Connections to read its "
          'threads from here.',
      retryable: false,
    ),
    BridgeLinkedThreadProblem.expired => (
      title: 'The link from $via to $label expired',
      detail:
          "Link it again in $via's Settings → Connections with a new "
          'pairing code.',
      retryable: false,
    ),
    BridgeLinkedThreadProblem.rejected => (
      title: '$label refused the read',
      detail: text,
      retryable: false,
    ),
    BridgeLinkedThreadProblem.threadNotFound => (
      title: 'This thread is no longer on $label',
      detail: 'It may have been deleted there.',
      retryable: false,
    ),
    BridgeLinkedThreadProblem.incompatible => (
      title: '$label needs an update',
      detail: text,
      retryable: false,
    ),
    BridgeLinkedThreadProblem.tooLarge => (
      title: 'This thread is too large to read here',
      detail: 'Open it on $label.',
      retryable: false,
    ),
    BridgeLinkedThreadProblem.unreachable => (
      title: '$label is not answering $via',
      detail: text,
      retryable: true,
    ),
    BridgeLinkedThreadProblem.unknown => (
      title: 'Could not read this thread through $via',
      detail: '$via may need an update before it can read linked threads.',
      retryable: true,
    ),
  };
}

class LinkedThreadPane extends StatefulWidget {
  const LinkedThreadPane({
    super.key,
    required this.linked,
    required this.source,
    required this.via,
    required this.title,
    required this.diffSettings,
    required this.onClose,
    this.onBack,
    this.onOpenInMain,
    this.onConnect,
    this.chatSettings,
  });

  final LinkedThread linked;
  final SessionBackend? source;
  final String via;
  final String title;
  final DiffSettingsController diffSettings;
  final VoidCallback onClose;
  final VoidCallback? onBack;
  final VoidCallback? onOpenInMain;
  final VoidCallback? onConnect;
  final ChatSettingsController? chatSettings;

  @override
  State<LinkedThreadPane> createState() => _LinkedThreadPaneState();
}

class _LinkedThreadPaneState extends State<LinkedThreadPane> {
  final _finding = ValueNotifier(false);

  LinkedThread get _linked => widget.linked;
  String get _label => _linked.label;

  @override
  void initState() {
    super.initState();
    _follow();
  }

  @override
  void didUpdateWidget(LinkedThreadPane old) {
    super.didUpdateWidget(old);
    if (!identical(old.source, widget.source)) _follow();
  }

  void _follow() => afterBuild(() => _linked.follow(widget.source));

  @override
  void dispose() {
    _linked.leave();
    _finding.dispose();
    super.dispose();
  }

  Widget _notice({required bool shown}) {
    final failure = _linked.failure.value;
    if (failure == null) return const SizedBox.shrink();
    final label = failure.label ?? _label;
    final (:title, :detail, :retryable) = _failed(failure, label, widget.via);
    return NoticeBox(
      icon: LucideIcons.triangleAlert,
      iconColor: shown ? context.ws.warning : context.ws.danger,
      title: title,
      description: [
        if (detail.isNotEmpty) detail,
        if (shown) 'Showing what was read before.',
      ].join(' '),
      actions: [
        if (retryable)
          GhostButton(label: 'Try again', onPressed: _linked.retry),
      ],
    );
  }

  Widget _bar() => ListenableBuilder(
    listenable: Listenable.merge([
      _linked.read,
      _linked.failure,
      _linked.state.thread.status,
    ]),
    builder: (context, _) {
      final working = _linked.state.thread.status.value != RunStatus.idle;
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space2,
        children: [
          if (_linked.read.value) _notice(shown: true),
          NoticeBox(
            icon: LucideIcons.eye,
            title: 'Read-only',
            description:
                'On $_label via ${widget.via}'
                '${working ? ' · Working' : ''}',
            actions: [
              if (widget.onConnect case final connect?)
                SecondaryButton(
                  icon: LucideIcons.plug,
                  label: 'Connect to interact',
                  onPressed: connect,
                ),
            ],
          ),
        ],
      );
    },
  );

  Widget _unread() => Padding(
    padding: const EdgeInsets.all(WsMetrics.space4),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(
          child: Align(
            alignment: Alignment.topCenter,
            child: ListenableBuilder(
              listenable: _linked.failure,
              builder: (context, _) => _linked.failure.value == null
                  ? Text(
                      'Reading from $_label…',
                      style: uiStyle(context.ws.textMuted),
                    )
                  : _notice(shown: false),
            ),
          ),
        ),
        _bar(),
      ],
    ),
  );

  Widget _chat() => CallbackShortcuts(
    bindings: Keymap.of(context)
        .bind({Command.findInThread: () => _finding.value = true}),
    child: ListenableBuilder(
      listenable: widget.diffSettings,
      builder: (context, chat) => ChatCodeScope(
        wrap: widget.diffSettings.value.wordWrap,
        onError: (text) => _linked.state.notify(NoticeLevel.error, text),
        child: chat!,
      ),
      child: ChatView(
        state: _linked.state,
        input: _bar(),
        finding: _finding,
        chatSettings: widget.chatSettings,
      ),
    ),
  );

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      SubagentHeader(
        title: widget.title,
        onBack: widget.onBack,
        onOpenInMain: widget.onOpenInMain,
        onClose: widget.onClose,
        trailing: [Text('on $_label', style: smallStyle(context.ws.textMuted))],
      ),
      Expanded(
        child: ValueListenableBuilder(
          valueListenable: _linked.read,
          builder: (context, read, _) => read ? _chat() : _unread(),
        ),
      ),
    ],
  );
}

class EarlierTurnsRow extends StatelessWidget {
  const EarlierTurnsRow(this.linked, {super.key});

  final LinkedThread linked;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: linked.earlier,
    builder: (context, earlier, _) {
      final small = smallStyle(context.ws.textMuted);
      final load = Center(
        child: GhostButton(
          label: 'Load earlier turns',
          onPressed: () => unawaited(linked.loadEarlier()),
        ),
      );
      return switch (earlier) {
        BridgeEarlierTurns.none => const SizedBox.shrink(),
        BridgeEarlierTurns.more => load,
        BridgeEarlierTurns.loading => Text(
          'Loading earlier turns…',
          textAlign: TextAlign.center,
          style: small,
        ),
        BridgeEarlierTurns.failed => Column(
          children: [
            Text('Could not load earlier turns. Try again.', style: small),
            load,
          ],
        ),
        BridgeEarlierTurns.full => Text(
          'No more turns fit here. The earlier ones are on ${linked.label}.',
          textAlign: TextAlign.center,
          style: small,
        ),
      };
    },
  );
}
