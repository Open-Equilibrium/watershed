import 'package:flutter/material.dart';

import '../rust/api/thread_tools.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_card_rows.dart';
import 'set_rules.dart';

typedef SourceOpener = VoidCallback? Function(BridgeInstructionSource source);

class const InstructionList({
  super.key = const Key('instruction list'),
  required final ThreadSession thread,
  required final bool divided,
  final SourceOpener? openerOf,
  final Widget? agentRow,
  final Widget? agentText,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final sources = thread.tools.instructions;
    final instance = thread.model.value?.instance;
    List<Widget> group(InstructionOrigin origin, String label) {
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

    final every = group(.everyAgent, 'Every agent');
    return CardSection(
      divided: divided,
      children: [
        const CardHeading(title: 'Instructions'),
        ...every,
        if (every.isNotEmpty &&
            instance != null &&
            !sharesHome(thread.providers.value, instance))
          const _Note('Claude Code and Codex only'),
        ...group(.project, 'This project'),
        ?agentRow,
        if (agentRow != null &&
            sources.any((source) => source.origin == .agent && source.changed))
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
            overflow: .ellipsis,
            textAlign: .end,
            style: smallStyle(
              open == null ? context.ws.textFaint : context.ws.accent,
            ),
          ),
        ),
      ],
    );
  }
}

class const _Changed() extends _Note {
  this : super('Changed since this thread started');
}

class const _Note(final String text) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Transform.translate(
    offset: const Offset(0, -WsMetrics.space1),
    child: Padding(
      padding: const .symmetric(horizontal: 10),
      child: Text(text, style: smallStyle(context.ws.textMuted)),
    ),
  );
}
