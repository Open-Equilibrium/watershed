import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../rust/api/workflows.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

String questionKey(BridgeWorkflowQuestion question) =>
    '${question.runId}\u0000${question.name}\u0000${question.asked}';

class WorkflowQuestionCard extends StatefulWidget {
  const WorkflowQuestionCard({
    super.key,
    required this.question,
    required this.runTitle,
    required this.answered,
    required this.onAnswer,
  });

  final BridgeWorkflowQuestion question;
  final String? runTitle;
  final String? answered;
  final Future<String?> Function(String choice, String? reason) onAnswer;

  @override
  State<WorkflowQuestionCard> createState() => _WorkflowQuestionCardState();
}

class _WorkflowQuestionCardState extends State<WorkflowQuestionCard> {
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
          ? '${armed.shown} needs a reason. Write it, then press ⌘ Enter'
          : 'Answer ${armed.shown}? Press ⌘ Enter';
    }
    return 'Click a choice.';
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final question = widget.question;
    final small = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    return Container(
      margin: const EdgeInsets.only(bottom: WsMetrics.space3),
      padding: const EdgeInsets.all(WsMetrics.space3),
      decoration: BoxDecoration(
        color: ws.surface,
        border: Border.all(color: ws.border),
        borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space2,
        children: [
          if (widget.runTitle case final title?) Text(title, style: small),
          Text(
            question.title,
            style: TextStyle(
              fontSize: WsMetrics.fsCompact,
              fontWeight: WsMetrics.fwMedium,
              color: ws.text,
            ),
          ),
          if (widget.answered case final answered?)
            Row(
              spacing: WsMetrics.space2,
              children: [
                Icon(LucideIcons.check, size: 16, color: ws.success),
                Expanded(
                  child: Text(
                    'Answered $answered. The run goes on without you.',
                    style: TextStyle(
                      fontSize: WsMetrics.fsCompact,
                      color: ws.text,
                    ),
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
                const SingleActivator(LogicalKeyboardKey.enter, meta: true):
                    _confirm,
                const SingleActivator(LogicalKeyboardKey.enter, control: true):
                    _confirm,
              },
              child: TextField(
                key: ValueKey('reason ${question.runId} ${question.name}'),
                controller: _reason,
                focusNode: _reasonFocus,
                enabled: _pending == null,
                minLines: 2,
                maxLines: 4,
                style: TextStyle(fontSize: WsMetrics.fsCompact, color: ws.text),
                decoration: InputDecoration(
                  isDense: true,
                  hintText: 'Reason. Goes with whichever answer you pick.',
                  hintStyle: TextStyle(color: ws.textFaint),
                  border: const OutlineInputBorder(),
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

class _Choice extends StatelessWidget {
  const _Choice({
    required this.choice,
    required this.armed,
    required this.enabled,
    required this.onTap,
  });

  final BridgeWorkflowChoice choice;
  final bool armed;
  final bool enabled;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Material(
      type: MaterialType.transparency,
      child: InkWell(
        onTap: enabled ? onTap : null,
        hoverColor: ws.hover,
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        child: Container(
          constraints: const BoxConstraints(minWidth: 176),
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          decoration: BoxDecoration(
            color: armed ? ws.accentSubtle : null,
            border: Border.all(color: armed ? ws.accent : ws.border),
            borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                choice.shown,
                style: TextStyle(
                  fontSize: WsMetrics.fsCompact,
                  fontWeight: WsMetrics.fwMedium,
                  color: ws.text,
                ),
              ),
              if (choice.description case final description?)
                Text(
                  description,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: WsMetrics.fsSmall,
                    color: ws.textMuted,
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
