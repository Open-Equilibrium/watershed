import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../dialog_form.dart';
import '../copied.dart';
import '../found_text.dart';
import '../menu.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_export.dart' show ExportPlatform;
import '../workspace/markdown_view.dart';
import '../workspace/paste.dart' show writeClipboard;
import 'plan_text.dart';

enum _PlanAction() {
  copy,
  download,
  save,
}

class const PlanCard({
  super.key,
  required final String text,
  required final SessionState state,
}) extends StatefulWidget {
  @override
  State<PlanCard> createState() => _PlanCardState();
}

class _PlanCardState() extends State<PlanCard> with Copied {
  static const _foldedHeight = 416.0;

  late var _plan = PlanText(widget.text);
  var _open = false;
  String? _path;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (FoundText.of(context)?.active != null) _open = true;
  }

  @override
  void didUpdateWidget(PlanCard old) {
    super.didUpdateWidget(old);
    if (old.text != widget.text) _plan = PlanText(widget.text);
  }

  Future<void> _download() async {
    final state = widget.state;
    final plan = _plan;
    try {
      final path = await ExportPlatform.saveLocation(plan.fileName);
      if (path != null) await ExportPlatform.write(path, plan.exported);
    } on Object catch (error) {
      state.notify(.error, _notSaved(error));
    }
  }

  Future<void> _save() async {
    final state = widget.state;
    final session = state.thread.session;
    if (session == null) return;
    final String folder;
    try {
      folder = (await session.fileShell()).folder;
    } on Object catch (error) {
      state.notify(.error, _notSaved(error));
      return;
    }
    if (!mounted) return;
    final path = TextEditingController(text: _path ?? _plan.fileName);
    final contents = _plan.exported;
    final saved = await askForm<String>(
      context,
      FormDialog(
        title: 'Save plan to workspace',
        action: 'Save',
        doing: 'Saving...',
        wait: 'The plan is being saved.',
        fields: [path],
        missing: () =>
            path.text.trim().isEmpty ? 'Enter a workspace path' : null,
        send: () async {
          final to = _path = path.text.trim();
          await session.writeFile(to, contents);
          return to;
        },
        failed: _notSaved,
        unseen: (error) => state.notify(.error, _notSaved(error)),
        children: (context, form) => [
          Text(
            'Enter a path relative to $folder.',
            style: DangerDialog.text(context),
          ),
          TextField(
            key: const Key('plan path'),
            controller: path,
            autofocus: true,
            enabled: !form.waiting,
            autocorrect: false,
            enableSuggestions: false,
            decoration: const InputDecoration(
              isDense: true,
              labelText: 'Workspace path',
            ),
          ),
        ],
      ),
    );
    if (saved != null) {
      state.notify(.info, 'Plan saved to workspace: $saved');
    }
  }

  static String _notSaved(Object error) => 'Could not save plan: $error';

  Widget _body(BuildContext context, {required bool folded}) {
    if (folded) {
      return ConstrainedBox(
        constraints: const BoxConstraints(maxHeight: _foldedHeight),
        child: SingleChildScrollView(
          physics: const NeverScrollableScrollPhysics(),
          child: MarkdownView(text: _plan.preview, chat: true),
        ),
      );
    }
    final body = MarkdownView(text: _plan.body, chat: true);
    final found = FoundText.of(context);
    final pattern = found?.pattern;
    if (found == null || pattern == null) return body;
    final active = found.active;
    return FoundText(
      pattern: pattern,
      active: active == null
          ? null
          : active - pattern.allMatches(_plan.title).length,
      place: found.place,
      child: body,
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final folds = _plan.folds;
    return Container(
      padding: const .all(WsMetrics.space4),
      decoration: roundedBox(ws.subtle),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space2,
        children: [
          Row(
            spacing: WsMetrics.space3,
            children: [
              Icon(LucideIcons.listTodo, size: 14, color: ws.textMuted),
              Text('Plan', style: smallStyle(ws.textMuted)),
              Expanded(
                child: Semantics(
                  header: true,
                  child: FoundMarks(context).text(
                    TextSpan(text: _plan.title),
                    style: Theme.of(context).textTheme.labelMedium,
                  ),
                ),
              ),
              MenuButton<_PlanAction>(
                icon: LucideIcons.ellipsis,
                tooltip: 'Plan actions',
                end: true,
                onSelected: (action) => switch (action) {
                  .copy => unawaited(
                    copying(
                      writeClipboard(_plan.exported),
                      onError: (text) => widget.state.notify(.error, text),
                    ),
                  ),
                  .download => unawaited(_download()),
                  .save => unawaited(_save()),
                },
                entries: (choose) => [
                  MenuRow(
                    label: copied ? 'Copied!' : 'Copy to clipboard',
                    onTap: () => choose(.copy),
                  ),
                  MenuRow(
                    label: 'Download as markdown',
                    onTap: () => choose(.download),
                  ),
                  if (!widget.state.thread.readOnly)
                    MenuRow(
                      label: 'Save to workspace',
                      onTap: () => choose(.save),
                    ),
                ],
              ),
            ],
          ),
          _body(context, folded: folds && !_open),
          if (folds)
            Center(
              child: SecondaryButton(
                label: _open ? 'Collapse plan' : 'Expand plan',
                onPressed: () => setState(() => _open = !_open),
              ),
            ),
        ],
      ),
    );
  }
}
