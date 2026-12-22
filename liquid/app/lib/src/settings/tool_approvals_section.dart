import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/tool_approvals.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

class ToolApprovalsSection extends HostPane {
  const ToolApprovalsSection({super.key, required super.host});

  @override
  State<ToolApprovalsSection> createState() => _ToolApprovalsSectionState();
}

class _ToolApprovalsSectionState extends HostPaneState<ToolApprovalsSection> {
  List<BridgeToolApproval> _approvals = const [];
  String? _problem;
  var _revoking = false;

  @override
  Future<void> read() async {
    try {
      final approvals = await widget.host.toolApprovals();
      if (!mounted) return;
      setState(() {
        _approvals = approvals;
        _problem = null;
      });
    } on Object catch (error) {
      if (!mounted) return;
      setState(() => _problem = 'Could not read the approved tools: $error');
    }
  }

  Future<void> _revoke(List<BridgeToolApproval> approvals) async {
    setState(() {
      _revoking = true;
      _problem = null;
    });
    try {
      await queue((host) => host.revokeToolApprovals(approvals));
      await read();
    } on Object catch (error) {
      if (mounted) {
        setState(() => _problem = 'Could not revoke the approval: $error');
      }
    } finally {
      if (mounted) setState(() => _revoking = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_approvals.isNotEmpty)
          Theme(
            data: Theme.of(context).copyWith(dividerColor: Colors.transparent),
            child: ExpansionTile(
              title: Row(
                children: [
                  Expanded(
                    child: Text(
                      toolApprovalsText.title,
                      style: uiStyle(ws.text, WsMetrics.fwSemibold),
                    ),
                  ),
                  Text(
                    '${_approvals.length} always allowed',
                    style: compactStyle(ws.textMuted),
                  ),
                ],
              ),
              iconColor: ws.textMuted,
              collapsedIconColor: ws.textMuted,
              shape: const Border(),
              collapsedShape: const Border(),
              tilePadding: EdgeInsets.zero,
              childrenPadding: EdgeInsets.zero,
              children: [
                for (final approval in _approvals) _row(approval),
                Align(
                  alignment: AlignmentDirectional.centerEnd,
                  child: SecondaryButton(
                    label: 'Reset all',
                    onPressed: _revoking
                        ? null
                        : () => unawaited(_revoke(_approvals)),
                    disabledReason: _waiting,
                  ),
                ),
              ],
            ),
          ),
        if (_problem case final problem?) WarningNotice(problem, danger: true),
      ],
    );
  }

  Widget _row(BridgeToolApproval approval) {
    final detail = '${approval.project} · ${approval.provider}';
    return SettingRow(
      title: approval.tool,
      description: detail,
      control: SecondaryButton(
        label: 'Revoke',
        semanticsLabel: 'Revoke approval for ${approval.tool} · $detail',
        onPressed: _revoking ? null : () => unawaited(_revoke([approval])),
        disabledReason: _waiting,
      ),
    );
  }
}

const _waiting = 'Wait until the approval is revoked';

const toolApprovalsText = SettingText(
  'T3 Code tools',
  'Tools agents may always use in a project. Revoke one to be asked again.',
);
