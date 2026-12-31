import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/history.dart';
import '../rust/api/workspace.dart';
import '../theme/theme.dart';
import '../workspace/follow.dart';
import '../workspace/history_dialog.dart' show changeRow;
import '../workspace/workspace_state.dart';
import '../owns.dart';

class const ProposedChanges({
  super.key,
  required final WorkspaceState workspace,
  required final BridgeProposal proposal,
  final ValueChanged<int>? onCount,
}) extends StatefulWidget {
  @override
  State<ProposedChanges> createState() => _ProposedChangesState();
}

class _ProposedChangesState() extends State<ProposedChanges> with Owns {
  static const _shown = 3;

  List<BridgeObjectChange> _changes = const [];
  String? _failed;
  bool _all = false;
  bool _reading = false;
  bool _stale = false;
  late final FollowedSources _followed = own(
    FollowedSources(
      widget.workspace,
      changed: () => unawaited(_read()),
      failed: widget.workspace.readFailed,
    ),
  );

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  @override
  void didUpdateWidget(ProposedChanges old) {
    super.didUpdateWidget(old);
    if (old.proposal.id != widget.proposal.id) unawaited(_read());
  }

  Future<void> _read() async {
    _stale = true;
    if (_reading) return;
    _reading = true;
    while (_stale && mounted) {
      _stale = false;
      await _readOnce(widget.proposal.id);
    }
    _reading = false;
  }

  Future<void> _readOnce(String proposal) async {
    var changes = const <BridgeObjectChange>[];
    String? failed;
    try {
      final read = await widget.workspace.workspace.proposedChanges(
        proposal: proposal,
      );
      if (mounted) _followed.sync(read.follows);
      changes = read.changes;
    } on Object catch (error) {
      failed = '$error';
    }
    if (!mounted || proposal != widget.proposal.id) return;
    setState(() {
      _changes = changes;
      _failed = failed;
    });
    widget.onCount?.call(changes.length);
  }

  @override
  Widget build(BuildContext context) {
    final more = _changes.length - _shown;
    return Column(
      crossAxisAlignment: .start,
      children: [
        for (final change in _all ? _changes : _changes.take(_shown))
          changeRow(context, change),
        if (more > 0 && !_all)
          GhostButton(
            label: 'Show ${counted(more, 'more change')}',
            onPressed: () => setState(() => _all = true),
          ),
        if (_failed case final failed?)
          Text(
            'What it would change cannot be shown: $failed',
            style: smallStyle(context.ws.textMuted),
          ),
      ],
    );
  }
}
