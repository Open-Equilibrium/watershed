import 'package:flutter/material.dart';

import '../rust/api/thread_tools.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_card_rows.dart';
import 'set_picker.dart' show sharesHome;

typedef SourceOpener = VoidCallback? Function(BridgeInstructionSource source);

class InstructionList extends StatelessWidget {
  const InstructionList({
    super.key = const Key('instruction list'),
    required this.thread,
    required this.divided,
    this.openerOf,
    this.agentRow,
    this.agentText,
  });

  final ThreadSession thread;
  final bool divided;
  final SourceOpener? openerOf;
  final Widget? agentRow;
  final Widget? agentText;

  @override
  Widget build(BuildContext context) {
    final sources = thread.tools.instructions;
    final instance = thread.model.value?.instance;
    List<Widget> group(BridgeInstructionOrigin origin, String label) {
      final own = [
        for (final source in sources)
          if (source.origin == origin) source,
      ];
      return [
        for (final (index, source) in own.indexed) ...[
          _source(context, index == 0 ? label : null, label, source),
          if (source.changed) const _Changed(),
        ],
      ];
    }

    final every = group(BridgeInstructionOrigin.everyAgent, 'Every agent');
    return CardSection(
      divided: divided,
      children: [
        const CardHeading(title: 'Instructions'),
        ...every,
        if (every.isNotEmpty &&
            instance != null &&
            !sharesHome(thread.providers.value, instance))
          const _Note('Claude Code and Codex only'),
        ...group(BridgeInstructionOrigin.project, 'This project'),
        ?agentRow,
        if (agentRow != null &&
            sources.any(
              (source) =>
                  source.origin == BridgeInstructionOrigin.agent &&
                  source.changed,
            ))
          const _Changed(),
        ?agentText,
      ],
    );
  }

  Widget _source(
    BuildContext context,
    String? shown,
    String label,
    BridgeInstructionSource source,
  ) {
    final open = openerOf?.call(source);
    return CardRow(
      onTap: open,
      children: [
        if (shown == null)
          Semantics(label: label, child: const SizedBox.shrink())
        else
          Text(shown),
        Expanded(
          child: Text(
            source.name,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            textAlign: TextAlign.end,
            style: TextStyle(
              color: open == null ? context.ws.textFaint : context.ws.accent,
              fontSize: WsMetrics.fsSmall,
            ),
          ),
        ),
      ],
    );
  }
}

class _Changed extends _Note {
  const _Changed() : super('Changed since this thread started');
}

class _Note extends StatelessWidget {
  const _Note(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Transform.translate(
    offset: const Offset(0, -WsMetrics.space1),
    child: Padding(
      padding: const EdgeInsets.symmetric(horizontal: 10),
      child: Text(
        text,
        style: TextStyle(
          color: context.ws.textMuted,
          fontSize: WsMetrics.fsSmall,
        ),
      ),
    ),
  );
}
