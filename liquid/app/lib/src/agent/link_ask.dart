import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../copied.dart';
import '../rust/api/timeline.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_ask.dart';
import 'thread_asks.dart';

String? _named(SessionState state, String? environment) {
  for (final address in state.hostAddresses) {
    if (environment != null && state.environmentOf(address) == environment) {
      return state.hostNameOf(address);
    }
  }
  return environment;
}

class LinkAsk(
  final SessionState state,
  final ThreadSession thread,
  final BridgeChatEvent event,
  final String request,
) extends StatelessWidget with AskCard, PlainAsk {
  this : super(key: ValueKey(request));

  @override
  AskHead get head => thread.headed(
    state,
    request,
    LucideIcons.link,
    'Link another agent host to ${state.hostNameOf(thread.address)}?',
  );

  @override
  AgentAsk ask(BuildContext context) {
    final here = state.hostNameOf(thread.address);
    final named = _named(state, event.to);
    return AgentAsk(
      host: here,
      box: [
        if (event.note case final reason?) AskQuote(reason),
        if (named != null) AskMuted('The host the agent names: “$named”'),
        const _Step('1', 'On the other host, run', ['meta remote on']),
        const _Step('', 'and then', ['meta invite --host']),
        _Step(
          '2',
          'On $here, run this and enter the pairing code when asked',
          const ['meta host add ADDRESS'],
        ),
        const AskMuted(
          'ADDRESS is the one step 1 printed, never one the agent names: '
          'the pairing code goes there.',
        ),
      ],
      then:
          'Liquid links nothing itself. Once linked, agents on $here can '
          'work on the other host at the access level of its invitation: '
          'auto, unless you add --access.',
      note: (.quiet, 'Once linked, tell the agent and dismiss.'),
      refusal: AskAnswer('Decline', (_) => thread.declineLink(request)),
      main: AskAnswer('Dismiss', (_) {
        state.ended(
          (thread.key, 'link', request),
          'Link · Dismissed',
          done: false,
        );
        return null;
      }),
    );
  }
}

class const _Step(
  final String number,
  final String text,
  final List<String> commands,
) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Row(
    crossAxisAlignment: .start,
    children: [
      SizedBox(
        width: WsMetrics.space5,
        child: Padding(
          padding: const .only(top: 2),
          child: Text(number, style: compactStyle(context.ws.textMuted)),
        ),
      ),
      Expanded(
        child: Wrap(
          crossAxisAlignment: .center,
          spacing: WsMetrics.space2,
          children: [
            Text(text),
            for (final command in commands)
              Row(
                mainAxisSize: .min,
                children: [
                  Flexible(
                    child: SelectableText(command, style: monoStyle(context)),
                  ),
                  CopyButton(
                    label: 'Copy $command',
                    copy: () => Clipboard.setData(ClipboardData(text: command)),
                    onError: null,
                  ),
                ],
              ),
          ],
        ),
      ),
    ],
  );
}
