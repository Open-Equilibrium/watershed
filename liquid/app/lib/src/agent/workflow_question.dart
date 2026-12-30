import 'package:flutter/material.dart';

import '../controls.dart';
import '../pasted_keys/key_pastes.dart';
import '../rust/api/workflows.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

String questionKey(BridgeWorkflowQuestion question) =>
    '${question.runId}\u0000${question.name}\u0000${question.asked}';

class const WorkflowQuestionCard({
  super.key,
  required final BridgeWorkflowQuestion question,
  required final String? runTitle,
  required final String? answered,
  required final Future<String?> Function(String choice, String? reason)
  onAnswer,
}) extends StatefulWidget {
  @override
  State<WorkflowQuestionCard> createState() => _WorkflowQuestionCardState();
}

class _WorkflowQuestionCardState() extends State<WorkflowQuestionCard> {
  final _reason = TextEditingController();
  final _reasonFocus = FocusNode();
  BridgeWorkflowChoice? _armed;
  String? _pending;
  String? _error;

  @override
  void initState() {
    super.initState();
    _reason.addListener(_changed);
  }

  @override
  void dispose() {
    _reason.dispose();
    _reasonFocus.dispose();
    super.dispose();
  }

  void _changed() => setState(() {});

  Future<void> _submit(BridgeWorkflowChoice choice) async {
    if (_pending != null || widget.answered != null) return;
    final reason = _reason.text.trim();
    if (choice.requireReason && reason.isEmpty) {
      setState(() => _armed = choice);
      _reasonFocus.requestFocus();
      return;
    }
    setState(() {
      _armed = null;
      _error = null;
      _pending = choice.shown;
    });
    final error = await widget.onAnswer(
      choice.value,
      reason.isEmpty ? null : reason,
    );
    if (!mounted) return;
    setState(() {
      _pending = null;
      _error = error;
    });
  }

  String _status() {
    if (_pending case final pending?) return 'Sending $pending…';
    if (_error case final error?) {
      return 'Not answered: $error. Nothing changed; try again.';
    }
    if (_armed case final armed?) {
      return _reason.text.trim().isEmpty
          ? '${armed.shown} needs a reason. Write it, then press ${shownKeys('⌘ Enter')}'
          : 'Answer ${armed.shown}? Press ${shownKeys('⌘ Enter')}';
    }
    return 'Click a choice.';
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final question = widget.question;
    final small = smallStyle(ws.textMuted);
    return Container(
      margin: const .only(bottom: WsMetrics.space3),
      padding: const .all(WsMetrics.space3),
      decoration: roundedBox(ws.surface, border: ws.border),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space2,
        children: [
          if (widget.runTitle case final title?) Text(title, style: small),
          Text(
            question.title,
            style: compactStyle(ws.text, WsMetrics.fwMedium),
          ),
          if (widget.answered case final answered?)
            Row(
              spacing: WsMetrics.space2,
              children: [
                Icon(LucideIcons.check, size: 16, color: ws.success),
                Expanded(
                  child: Text(
                    'Answered $answered. The run goes on without you.',
                    style: compactStyle(ws.text),
                  ),
                ),
              ],
            )
          else ...[
            Wrap(
              spacing: WsMetrics.space2,
              runSpacing: WsMetrics.space2,
              children: [
                for (final choice in question.choices)
                  _Choice(
                    choice: choice,
                    armed: choice == _armed,
                    enabled: _pending == null,
                    onTap: () => _submit(choice),
                  ),
              ],
            ),
            CallbackShortcuts(
              bindings: {
                withLead(.enter): _confirm,
                const SingleActivator(.enter, control: true): _confirm,
              },
              child: WithoutKeys(
                builder: (keys) => TextField(
                  key: ValueKey('reason ${question.runId} ${question.name}'),
                  controller: _reason,
                  focusNode: _reasonFocus,
                  enabled: _pending == null,
                  minLines: 2,
                  maxLines: 4,
                  style: compactStyle(ws.text),
                  decoration: InputDecoration(
                    isDense: true,
                    hintText: 'Reason. Goes with whichever answer you pick.',
                    hintStyle: TextStyle(color: ws.textFaint),
                    border: const OutlineInputBorder(),
                  ),
                  inputFormatters: [keys],
                  contextMenuBuilder: keys.menu,
                ),
              ),
            ),
            Text(
              _status(),
              style: small.copyWith(color: _error == null ? null : ws.danger),
            ),
          ],
        ],
      ),
    );
  }

  void _confirm() {
    if (_armed case final armed?) _submit(armed);
  }
}

class const _Choice({
  required final BridgeWorkflowChoice choice,
  required final bool armed,
  required final bool enabled,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Material(
      type: .transparency,
      child: InkButton(
        selected: armed,
        onTap: enabled ? onTap : null,
        hoverColor: ws.hover,
        borderRadius: .circular(WsMetrics.radius),
        child: Container(
          constraints: const BoxConstraints(minWidth: 176),
          padding: const .symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          decoration: roundedBox(
            armed ? ws.accentSubtle : null,
            border: armed ? ws.accent : ws.border,
          ),
          child: Column(
            crossAxisAlignment: .start,
            mainAxisSize: .min,
            children: [
              Text(
                choice.shown,
                style: compactStyle(ws.text, WsMetrics.fwMedium),
              ),
              if (choice.description case final description?)
                Text(
                  description,
                  maxLines: 2,
                  overflow: .ellipsis,
                  style: smallStyle(ws.textMuted),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
