import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../copied.dart';
import '../found_text.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_export.dart' show ExportPlatform;
import '../workspace/markdown_view.dart';
import '../workspace/paste.dart' show writeClipboard;
import 'plan_text.dart';

enum _PlanAction { copy, download, save }

class PlanCard extends StatefulWidget {
  const PlanCard({super.key, required this.text, required this.state});

  final String text;
  final SessionState state;

  @override
  State<PlanCard> createState() => _PlanCardState();
}

class _PlanCardState extends State<PlanCard> with Copied {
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
      state.notify(NoticeLevel.error, 'Could not save plan: $error');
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
      state.notify(NoticeLevel.error, 'Could not save plan: $error');
      return;
    }
    if (!mounted) return;
    await showOwnedDialog<void>(
      context: context,
      builder: (_) => _SavePlanDialog(
        state: state,
        session: session,
        folder: folder,
        path: _path ?? _plan.fileName,
        contents: _plan.exported,
        onPath: (path) => _path = path,
      ),
    );
  }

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
      padding: const EdgeInsets.all(WsMetrics.space4),
      decoration: roundedBox(ws.subtle),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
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
                  _PlanAction.copy => unawaited(
                    copying(
                      writeClipboard(_plan.exported),
                      onError: (text) =>
                          widget.state.notify(NoticeLevel.error, text),
                    ),
                  ),
                  _PlanAction.download => unawaited(_download()),
                  _PlanAction.save => unawaited(_save()),
                },
                entries: (choose) => [
                  MenuRow(
                    label: copied ? 'Copied!' : 'Copy to clipboard',
                    onTap: () => choose(_PlanAction.copy),
                  ),
                  MenuRow(
                    label: 'Download as markdown',
                    onTap: () => choose(_PlanAction.download),
                  ),
                  if (!widget.state.thread.readOnly)
                    MenuRow(
                      label: 'Save to workspace',
                      onTap: () => choose(_PlanAction.save),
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

class _SavePlanDialog extends StatefulWidget {
  const _SavePlanDialog({
    required this.state,
    required this.session,
    required this.folder,
    required this.path,
    required this.contents,
    required this.onPath,
  });

  final SessionState state;
  final SessionBackend session;
  final String folder;
  final String path;
  final String contents;
  final ValueChanged<String> onPath;

  @override
  State<_SavePlanDialog> createState() => _SavePlanDialogState();
}

class _SavePlanDialogState extends State<_SavePlanDialog> {
  late final _path = TextEditingController(text: widget.path);
  var _saving = false;

  @override
  void dispose() {
    _path.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final path = _path.text.trim();
    final state = widget.state;
    widget.onPath(path);
    setState(() => _saving = true);
    try {
      await widget.session.writeFile(path, widget.contents);
    } on Object catch (error) {
      state.notify(NoticeLevel.error, 'Could not save plan: $error');
      if (mounted) setState(() => _saving = false);
      return;
    }
    state.notify(NoticeLevel.info, 'Plan saved to workspace: $path');
    if (mounted) Navigator.of(context).pop();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _path,
    builder: (context, _) {
      final empty = _path.text.trim().isEmpty;
      return ActionDialog(
        title: 'Save plan to workspace',
        dismissible: !_saving,
        dismissReason: 'The plan is being saved.',
        actions: [
          PrimaryButton(
            label: _saving ? 'Saving...' : 'Save',
            onPressed: empty || _saving ? null : () => unawaited(_save()),
            disabledReason: empty
                ? 'Enter a workspace path'
                : 'The plan is being saved.',
          ),
        ],
        children: [
          Text(
            'Enter a path relative to ${widget.folder}.',
            style: DangerDialog.text(context),
          ),
          TextField(
            key: const Key('plan path'),
            controller: _path,
            autofocus: true,
            enabled: !_saving,
            autocorrect: false,
            enableSuggestions: false,
            decoration: const InputDecoration(
              isDense: true,
              labelText: 'Workspace path',
            ),
          ),
        ],
      );
    },
  );
}
