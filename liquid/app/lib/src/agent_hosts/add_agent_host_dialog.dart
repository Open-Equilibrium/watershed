import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/tokens.g.dart';
import 'agent_hosts.dart';

class AddAgentHostDialog extends StatefulWidget {
  const AddAgentHostDialog({super.key, required this.hosts});

  final AgentHostsController hosts;

  @override
  State<AddAgentHostDialog> createState() => _AddAgentHostDialogState();
}

class _AddAgentHostDialogState extends State<AddAgentHostDialog> {
  final _address = TextEditingController();
  final _addressFocus = FocusNode(debugLabel: 'agent host address');
  final _code = TextEditingController();
  String? _problem;
  bool _adding = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _addressFocus.requestFocus();
    });
  }

  @override
  void dispose() {
    _address.dispose();
    _addressFocus.dispose();
    _code.dispose();
    super.dispose();
  }

  Future<void> _add() async {
    final address = _address.text.trim();
    final code = _code.text.trim();
    final listed = widget.hosts.value.hosts
        .where((host) => host.address == address)
        .firstOrNull;
    if (address.isEmpty || code.isEmpty) {
      setState(
        () => _problem = 'Enter the address and pairing code; nothing changed.',
      );
      return;
    }
    if (listed case final host?) {
      setState(
        () => _problem =
            'Could not add the agent host; nothing changed. ${host.name} is already listed.',
      );
      return;
    }
    setState(() {
      _adding = true;
      _problem = null;
    });
    try {
      final host = await widget.hosts.pair(address, code);
      if (mounted) Navigator.of(context).pop(host);
    } on AgentHostsError catch (error) {
      if (mounted) {
        setState(() {
          _adding = false;
          _problem = error.message;
        });
      }
    }
  }

  Widget _field(
    BuildContext context,
    String label,
    TextEditingController controller,
    String hint, {
    FocusNode? focus,
    VoidCallback? onSubmitted,
  }) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    spacing: WsMetrics.space2,
    children: [
      ExcludeSemantics(child: Text(label, style: DangerDialog.text(context))),
      MergeSemantics(
        child: Semantics(
          label: label,
          child: TextField(
            controller: controller,
            focusNode: focus,
            enabled: !_adding,
            autocorrect: false,
            enableSuggestions: false,
            onSubmitted: onSubmitted == null ? null : (_) => onSubmitted(),
            decoration: InputDecoration(isDense: true, hintText: hint),
          ),
        ),
      ),
    ],
  );

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: 'Add Agent Host',
    dismissible: !_adding,
    dismissReason: 'Wait until the agent host is added',
    actions: [
      PrimaryButton(
        label: _adding ? 'Adding…' : 'Add agent host',
        onPressed: _adding ? null : () => unawaited(_add()),
        disabledReason: 'Wait until the agent host is added',
      ),
    ],
    children: [
      Text(
        'On the other host, run meta remote on, then meta invite --device. Enter the address and pairing code it shows.',
        style: DangerDialog.text(context),
      ),
      _field(context, 'Host', _address, 'ws://host:3774', focus: _addressFocus),
      _field(
        context,
        'Pairing code',
        _code,
        'XXXX-XXXX',
        onSubmitted: () => unawaited(_add()),
      ),
      if (_problem case final problem?) WarningNotice(problem, danger: true),
    ],
  );
}
