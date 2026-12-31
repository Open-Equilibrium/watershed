import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../setting_text.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

class const ToolApprovalsSection({super.key, required super.host})
    extends HostPane {
  @override
  State<ToolApprovalsSection> createState() => _ToolApprovalsSectionState();
}

class _ToolApprovalsSectionState() extends HostPaneState<ToolApprovalsSection> {
  late final _held = hold('approved tools', () => widget.host.toolApprovals());

  void _revoke(List<ToolApproval> approvals) => unawaited(
    _held.act(
      'Could not revoke the approval',
      () => queue((host) => host.revokeToolApprovals(approvals)),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final approvals = _held.value ?? const <ToolApproval>[];
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (approvals.isNotEmpty)
          SettingsFold(
            title: toolApprovalsText.title,
            titleStyle: uiStyle(context.ws.text, WsMetrics.fwSemibold),
            count: '${approvals.length} always allowed',
            children: [
              for (final approval in approvals) _row(approval),
              Align(
                alignment: .centerEnd,
                child: SecondaryButton(
                  label: 'Reset all',
                  onPressed: _held.acting ? null : () => _revoke(approvals),
                  disabledReason: _waiting,
                ),
              ),
            ],
          ),
        if (_held.problem case final problem?)
          WarningNotice(problem, danger: true),
      ],
    );
  }

  Widget _row(ToolApproval approval) {
    final detail = '${approval.project} · ${approval.provider}';
    return SettingRow(
      title: approval.tool,
      description: detail,
      control: SecondaryButton(
        label: 'Revoke',
        semanticsLabel: 'Revoke approval for ${approval.tool} · $detail',
        onPressed: _held.acting ? null : () => _revoke([approval]),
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
