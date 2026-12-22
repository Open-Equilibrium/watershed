import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../rust/api/timeline.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'notice_box.dart';

const _inviteCommand = 'meta invite --host';
const _addCommand = 'meta host add ADDRESS';

class LinkRequestCard extends StatefulWidget {
  const LinkRequestCard({
    super.key,
    required this.state,
    required this.event,
    required this.request,
  });

  final SessionState state;
  final BridgeChatEvent event;
  final String request;

  @override
  State<LinkRequestCard> createState() => _LinkRequestCardState();
}

class _LinkRequestCardState extends State<LinkRequestCard> {
  bool _declining = false;

  SessionState get _state => widget.state;

  Future<void> _decline() async {
    if (_declining) return;
    setState(() => _declining = true);
    await _state.thread.declineLink(widget.request);
    if (mounted) setState(() => _declining = false);
  }

  void _dismiss() => _state.dismissedLinks.value = {
    ..._state.dismissedLinks.value,
    widget.request,
  };

  String? get _named {
    final named = widget.event.to;
    for (final address in _state.hostAddresses) {
      if (named != null && _state.environmentOf(address) == named) {
        return _state.hostNameOf(address);
      }
    }
    return named;
  }

  @override
  Widget build(BuildContext context) {
    final named = _named;
    final here = _state.hostNameOf(_state.thread.address);
    return NoticeBox(
      icon: LucideIcons.monitor,
      title: 'Link another agent host to $here?',
      description: [
        if (widget.event.note case final reason?) 'The agent writes: “$reason”',
        if (named != null) 'The host the agent names: “$named”',
      ].join('\n'),
      below: Padding(
        padding: const EdgeInsets.only(top: WsMetrics.space2),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            _text(
              'Liquid links nothing itself. Once linked, agents here can work '
              'on the other host at the access level of its invitation: auto, '
              'unless you add --access. On the other host, run meta remote on '
              'and then:',
            ),
            const _Command(_inviteCommand),
            _text(
              'It prints an address and a pairing code. Then run this on '
              '$here and enter the code when asked:',
            ),
            const _Command(_addCommand),
            _text(
              'In place of ADDRESS, put the address meta invite printed on '
              'the other host, never one the agent names: the pairing code '
              'goes there. The agent does not notice the link by itself, so '
              'tell it and dismiss this request.',
            ),
          ],
        ),
      ),
      actions: [
        GhostButton(label: 'Decline', onPressed: () => unawaited(_decline())),
        GhostButton(label: 'Dismiss', onPressed: _dismiss),
      ],
    );
  }

  Widget _text(String text) =>
      Text(text, style: smallStyle(context.ws.textMuted));
}

class _Command extends StatelessWidget {
  const _Command(this.command);

  final String command;

  @override
  Widget build(BuildContext context) => Row(
    children: [
      Flexible(child: SelectableText(command, style: monoStyle(context))),
      LiquidIconButton(
        icon: LucideIcons.copy,
        tooltip: 'Copy command',
        semanticsLabel: 'Copy $command',
        onPressed: () =>
            unawaited(Clipboard.setData(ClipboardData(text: command))),
      ),
    ],
  );
}
