import 'package:flutter/material.dart';

import '../controls.dart';
import '../dialog_form.dart';
import '../owned_subtree.dart';
import '../rust/api/events.dart';
import '../rust/api/git.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/session_state.dart';
import '../text.dart' show OwnsText;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

Future<void> showCommitDialog(
  BuildContext context,
  GitState git,
  BridgeGitStatus shown, {
  GitAction action = .commit,
}) async {
  final files = await commitFiles(git.backend, shown.changes);
  if (!context.mounted) return;
  await showOwnedDialog<void>(
    context: context,
    builder: (_) =>
        _CommitDialog(git: git, shown: shown, files: files, action: action),
  );
}

class const _CommitDialog({
  required final GitState git,
  required final BridgeGitStatus shown,
  required final List<BridgeFileChange> files,
  required final GitAction action,
}) extends StatefulWidget {
  @override
  State<_CommitDialog> createState() => _CommitDialogState();
}

class _CommitDialogState() extends State<_CommitDialog> with OwnsText {
  @override
  final input = TextEditingController();
  late final _excluded = {
    for (final file in _files)
      if (file.path.endsWith('/')) file.path,
  };
  bool _editing = false;
  late BridgeGitStatus _shown = widget.shown;
  late List<BridgeFileChange> _files = widget.files;

  void _refresh(BridgeGitStatus status, List<BridgeFileChange> next) {
    if (!mounted) return;
    final known = {for (final file in _files) file.path};
    setState(() {
      _excluded.addAll(
        next.map((file) => file.path).where((path) => !known.contains(path)),
      );
      if (status.headSha != _shown.headSha) _operation = null;
      _shown = status;
      _files = next;
    });
  }

  String? _error;
  String? _operation;

  Future<void> _commit(
    List<BridgeFileChange> chosen, {
    bool onNewBranch = false,
  }) async {
    final text = input.text.trim();
    final error = await widget.git.run(
      _operation == null ? widget.action : .finishOperation,
      _shown,
      message: text.isEmpty ? null : text,
      files: chosen,
      reviewed: _files,
      refresh: _refresh,
      featureBranch: onNewBranch,
    );
    if (!mounted || ModalRoute.isCurrentOf(context) != true) return;
    if (error == null) {
      Navigator.of(context).pop();
    } else {
      setState(() {
        _error = error;
        for (final name in ['merge', 'cherry-pick', 'revert']) {
          if (error.endsWith(
            'Cannot commit selected files during a $name. Commit all files to finish the $name.',
          )) {
            _operation = name;
            _error = null;
          }
        }
      });
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.git.running,
    builder: (context, _) {
      final ws = context.ws;
      final status = _shown;
      final files = _files;
      final label = switch (widget.action) {
        .commitPush => 'Commit & push',
        .commitPushPullRequest =>
          'Commit, push & ${terminologyFor(status).short}',
        _ => 'Commit',
      };
      final confirm =
          widget.action != .commit &&
              status.defaultBranch &&
              status.branch != null
          ? defaultBranchCopy(
              widget.action,
              status.branch!,
              includesCommit: true,
              terms: terminologyFor(status),
            )
          : null;
      final busy = widget.git.busy;
      final chosen = [
        for (final file in files)
          if (!_excluded.contains(file.path)) file,
      ];
      final all = chosen.length == files.length;
      final none = chosen.isEmpty;
      final operation = _operation;
      final partial = operation != null && !all;
      final muted = compactStyle(ws.textMuted);
      const noChange = 'Choose at least one change to commit';
      return ActionDialog(
        title: operation == null
            ? confirm?.title ?? 'Commit changes'
            : 'Finish $operation?',
        cancelFirst: operation != null || confirm != null,
        dismiss: busy ? 'Hide' : (confirm != null ? 'Abort' : null),
        actions: [
          PrimaryButton(
            label: operation == null
                ? confirm?.continueLabel ?? label
                : 'Finish $operation',
            onPressed: none || busy || partial ? null : () => _commit(chosen),
            disabledReason: partial
                ? 'Select all changes to continue.'
                : busy
                ? 'Commit in progress.'
                : noChange,
          ),
          if (operation == null)
            SecondaryButton(
              label: confirm == null
                  ? '$label on new branch'
                  : 'Check out feature branch & continue',
              onPressed: none || busy
                  ? null
                  : () => _commit(chosen, onNewBranch: true),
              disabledReason: busy ? 'Commit in progress.' : noChange,
            ),
        ],
        children: [
          if (widget.git.running.value case final running?) Text(running.label),
          if (operation == null && confirm != null)
            Text(confirm.description, style: DangerDialog.text(context)),
          if (operation != null)
            WarningNotice(
              'Finishing this $operation commits all changes in this checkout, including any added before Git finishes. Review them and select every file to continue.',
            ),
          if (_error case final error?) WarningNotice(error, danger: true),
          Text(
            'Review and confirm your commit. Leave the message blank to auto-generate one.',
            style: DangerDialog.text(context),
          ),
          Container(
            padding: const .all(WsMetrics.space4),
            decoration: roundedBox(ws.subtle),
            child: Column(
              crossAxisAlignment: .stretch,
              spacing: WsMetrics.space3,
              children: [
                Row(
                  spacing: WsMetrics.space4,
                  children: [
                    Text('Branch', style: muted),
                    Expanded(
                      child: OneLine(
                        status.branch ?? '(detached HEAD)',
                        compactStyle(ws.text, WsMetrics.fwMedium),
                      ),
                    ),
                    if (status.defaultBranch)
                      Text('Default branch', style: smallStyle(ws.warning)),
                  ],
                ),
                Row(
                  spacing: WsMetrics.space2,
                  children: [
                    if (_editing && files.isNotEmpty)
                      Checkbox(
                        tristate: true,
                        value: none ? false : (all ? true : null),
                        onChanged: widget.git.busy
                            ? null
                            : (_) => setState(() {
                                if (all) {
                                  _excluded.addAll(
                                    files.map((file) => file.path),
                                  );
                                } else {
                                  _excluded.clear();
                                }
                              }),
                      ),
                    Text('Files', style: muted),
                    if (!all && !_editing)
                      Text(
                        '(${chosen.length} of ${files.length})',
                        style: muted,
                      ),
                    const Spacer(),
                    if (files.isNotEmpty)
                      GhostButton(
                        label: _editing ? 'Done' : 'Edit',
                        onPressed: () => setState(() => _editing = !_editing),
                      ),
                  ],
                ),
                if (files.isEmpty)
                  Text('none', style: TextStyle(fontSize: WsMetrics.fsCompact))
                else
                  Column(
                    crossAxisAlignment: .stretch,
                    children: [
                      Container(
                        height: 176,
                        decoration: roundedBox(ws.surface),
                        child: ListView(
                          padding: const .all(WsMetrics.space2),
                          children: [
                            for (final file in files) _row(context, file),
                          ],
                        ),
                      ),
                      Align(alignment: .centerRight, child: _counts(chosen)),
                    ],
                  ),
              ],
            ),
          ),
          DialogField(
            label: 'Commit message (optional)',
            controller: input,
            maxLines: 4,
            placeholder: 'Leave empty to auto-generate',
            enabled: !busy,
          ),
        ],
      );
    },
  );

  Widget _counts(List<BridgeFileChange> files) {
    final ws = context.ws;
    return Text.rich(
      TextSpan(
        children: [
          TextSpan(
            text: '+${files.fold(0, (sum, file) => sum + file.added)}',
            style: TextStyle(color: ws.diffAddStrong),
          ),
          TextSpan(text: ' / ', style: compactStyle(ws.textMuted)),
          TextSpan(
            text: '-${files.fold(0, (sum, file) => sum + file.removed)}',
            style: TextStyle(color: ws.diffDelStrong),
          ),
        ],
      ),
      style: monoStyle(context),
    );
  }

  Widget _row(BuildContext context, BridgeFileChange file) {
    final ws = context.ws;
    final excluded = _excluded.contains(file.path);
    final muted = compactStyle(ws.textMuted);
    return Row(
      spacing: WsMetrics.space2,
      children: [
        if (_editing)
          Checkbox(
            value: !excluded,
            onChanged: widget.git.busy
                ? null
                : (_) => setState(() {
                    if (excluded) {
                      _excluded.remove(file.path);
                    } else {
                      _excluded.add(file.path);
                    }
                  }),
          ),
        Expanded(
          child: Column(
            crossAxisAlignment: .start,
            children: [
              OneLine(
                file.shown,
                monoStyle(context, color: excluded ? ws.textMuted : null),
              ),
              if (file.path.endsWith('/'))
                Text('Git could not list files', style: muted),
            ],
          ),
        ),
        if (excluded) Text('Excluded', style: muted) else _counts([file]),
      ],
    );
  }
}
