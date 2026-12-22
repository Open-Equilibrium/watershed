import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'failures.dart';

class PullRequestText extends StatefulWidget {
  const PullRequestText({
    super.key,
    required this.state,
    required this.text,
    required this.canEdit,
    required this.shown,
    required this.fieldLabel,
    required this.failure,
    required this.write,
    required this.onSaved,
    this.multiline = false,
  });

  final SessionState state;
  final String text;
  final bool canEdit;
  final Widget shown;
  final String fieldLabel;
  final String failure;
  final bool multiline;
  final Future<void> Function(String text) write;
  final Future<void> Function() onSaved;

  @override
  State<PullRequestText> createState() => _PullRequestTextState();
}

class _PullRequestTextState extends State<PullRequestText> {
  final _text = TextEditingController();
  bool _editing = false;
  bool _saving = false;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  void _edit() => setState(() {
    _text.text = widget.text;
    _editing = true;
  });

  void _cancel() => setState(() => _editing = false);

  Future<void> _save() async {
    if (_saving) return;
    final text = widget.multiline ? _text.text : _text.text.trim();
    final PullRequestText(:write, :onSaved) = widget;
    if ((!widget.multiline && text.isEmpty) || text == widget.text) {
      return _cancel();
    }
    setState(() {
      _editing = false;
      _saving = true;
    });
    final saved = await widget.state.reported(
      widget.failure,
      () => write(text),
    );
    if (mounted) {
      setState(() {
        _saving = false;
        if (!saved && !_editing) {
          _text.text = text;
          _editing = true;
        }
      });
    }
    if (saved) await onSaved();
  }

  @override
  Widget build(BuildContext context) {
    if (!_editing) return _reading(context);
    final field = CallbackShortcuts(
      bindings: {
        const Keys(LogicalKeyboardKey.escape).activator: _cancel,
        const SingleActivator(LogicalKeyboardKey.enter, meta: true): () =>
            unawaited(_save()),
      },
      child: Semantics(
        label: widget.fieldLabel,
        child: TextField(
          key: Key(widget.fieldLabel),
          controller: _text,
          autofocus: true,
          minLines: widget.multiline ? 3 : 1,
          maxLines: widget.multiline ? 12 : 1,
          style: compactStyle(context.ws.text),
          onSubmitted: widget.multiline ? null : (_) => unawaited(_save()),
          decoration: const InputDecoration(isDense: true),
        ),
      ),
    );
    final buttons = [
      GhostButton(label: 'Cancel', onPressed: _cancel),
      PrimaryButton(label: 'Save', onPressed: () => unawaited(_save())),
    ];
    return widget.multiline
        ? Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: WsMetrics.space2,
            children: [
              field,
              Row(
                mainAxisAlignment: MainAxisAlignment.end,
                spacing: WsMetrics.space2,
                children: buttons,
              ),
            ],
          )
        : Row(
            spacing: WsMetrics.space2,
            children: [
              Expanded(child: field),
              ...buttons,
            ],
          );
  }

  Widget _reading(BuildContext context) {
    final saving = Text('Saving...', style: smallStyle(context.ws.textMuted));
    if (widget.multiline) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space2,
        children: [
          widget.shown,
          if (_saving)
            saving
          else if (widget.canEdit)
            Align(
              alignment: Alignment.centerLeft,
              child: GhostButton(label: 'Edit description', onPressed: _edit),
            ),
        ],
      );
    }
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: WsMetrics.space1,
      children: [
        Flexible(child: widget.shown),
        if (_saving)
          saving
        else if (widget.canEdit)
          LiquidIconButton(
            icon: LucideIcons.pencil,
            tooltip: 'Edit title',
            onPressed: _edit,
          ),
      ],
    );
  }
}
