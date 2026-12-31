import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../browser/browser_address.dart' show browserHostOf, browserIsLoopback;
import '../controls.dart';
import '../diff/diff_settings.dart';
import '../rust/api/linked_thread.dart';
import '../rust/third_party/meta_harness_core.dart';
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

(String, String) _failed(
  BridgeLinkedThreadFailure failure,
  String label,
  String via,
) => switch (failure.problem) {
  .disabled => ('Linked environments is off on $via', failure.message),
  .unknownLink => (
    '$via is no longer linked to $label',
    "Link it again in $via's Settings → Connections to read its threads from "
        'here.',
  ),
  .expired => (
    'The link from $via to $label expired',
    "Link it again in $via's Settings → Connections with a new pairing code.",
  ),
  .rejected => ('$label refused the read', failure.message),
  .threadNotFound => (
    'This thread is no longer on $label',
    'It may have been deleted there.',
  ),
  .incompatible => ('$label needs an update', failure.message),
  .tooLarge => ('This thread is too large to read here', 'Open it on $label.'),
  .unreachable => ('$label is not answering $via', failure.message),
  .unknown => (
    'Could not read this thread through $via',
    '$via may need an update before it can read linked threads.',
  ),
};

class const LinkedThreadPane({
  super.key,
  required final LinkedThread linked,
  required final SessionBackend? source,
  required final String via,
  required final String title,
  required final DiffSettingsController diffSettings,
  required final VoidCallback onClose,
  final VoidCallback? onBack,
  final VoidCallback? onOpenInMain,
  final VoidCallback? onConnect,
  final ChatSettingsController? chatSettings,
}) extends StatefulWidget {
  @override
  State<LinkedThreadPane> createState() => _LinkedThreadPaneState();
}

class _LinkedThreadPaneState() extends State<LinkedThreadPane> {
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
    final (title, detail) = _failed(failure, label, widget.via);
    return NoticeBox(
      icon: LucideIcons.triangleAlert,
      iconColor: shown ? context.ws.warning : context.ws.danger,
      title: title,
      description: [
        if (detail.isNotEmpty) detail,
        if (shown) 'Showing what was read before.',
      ].join(' '),
      actions: [
        if (failure.problem case .unreachable || .unknown)
          GhostButton(label: 'Try again', onPressed: _linked.retry),
      ],
    );
  }

  Widget _bar() => ListenableBuilder(
    listenable: .merge([
      _linked.read,
      _linked.failure,
      _linked.state.thread.status,
    ]),
    builder: (context, _) {
      final working = _linked.state.thread.status.value != RunStatus.idle;
      return Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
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
    padding: const .all(WsMetrics.space4),
    child: Column(
      crossAxisAlignment: .stretch,
      children: [
        Expanded(
          child: Align(
            alignment: .topCenter,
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

  bool _tookLink(String url) {
    final address = Uri.tryParse(url);
    if (address == null || !browserIsLoopback(address)) return false;
    _linked.state.notify(
      .info,
      '${browserHostOf(address)} runs on $_label. This tab only reads the '
      'thread; open the thread itself to follow the link.',
    );
    return true;
  }

  Widget _chat() => CallbackShortcuts(
    bindings: Keymap.of(context)
        .bind({.findInThread: () => _finding.value = true}),
    child: ListenableBuilder(
      listenable: widget.diffSettings,
      builder: (context, chat) => ChatCodeScope(
        wrap: widget.diffSettings.value.wordWrap,
        onError: (text) => _linked.state.notify(.error, text),
        tookLink: _tookLink,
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
    crossAxisAlignment: .stretch,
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

class const EarlierTurnsRow(final ThreadSession thread, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: thread.earlier,
    builder: (context, earlier, _) {
      final small = smallStyle(context.ws.textMuted);
      final load = Center(
        child: GhostButton(
          label: 'Load earlier turns',
          onPressed: () => unawaited(thread.loadEarlier()),
        ),
      );
      return switch (earlier) {
        EarlierTurns.none => const SizedBox.shrink(),
        EarlierTurns.more => load,
        EarlierTurns.loading => Text(
          'Loading earlier turns…',
          textAlign: .center,
          style: small,
        ),
        EarlierTurns.failed => Column(
          children: [
            Text('Could not load earlier turns. Try again.', style: small),
            load,
          ],
        ),
        EarlierTurns.full => Text(
          'No more turns fit here. The earlier ones are on '
          '${thread.linked?.label}.',
          textAlign: .center,
          style: small,
        ),
      };
    },
  );
}
