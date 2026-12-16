import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/central_config.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'central_config.dart';
import 'host_settings_pane.dart';

enum _Kind { instruction, skill, mcp }

class AgentsPane extends StatefulWidget {
  const AgentsPane({super.key, required this.config});

  final CentralConfig config;

  @override
  State<AgentsPane> createState() => _AgentsPaneState();
}

class _AgentsPaneState extends State<AgentsPane> {
  BridgeCentralConfig? _config;
  String? _problem;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    try {
      final config = await widget.config.read();
      if (mounted) {
        setState(() {
          _config = config;
          _problem = null;
        });
      }
    } on Object catch (error) {
      if (mounted) {
        setState(
          () => _problem =
              'Could not read this Mac’s agent configuration: $error',
        );
      }
    }
  }

  Future<void> _open(_Kind kind, BridgeConfigItem item) async {
    await showDialog<bool>(
      context: context,
      builder: (_) =>
          _ItemDialog(config: widget.config, kind: kind, item: item),
    );
    unawaited(_read());
  }

  Widget _list(String title, List<BridgeConfigItem> items, _Kind kind) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SettingsSectionTitle(title),
        for (final item in items)
          InkWell(
            key: ValueKey('${kind.name} ${item.name}'),
            onTap: () => unawaited(_open(kind, item)),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      item.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  if (item.liquid)
                    Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: WsMetrics.space2,
                      ),
                      decoration: BoxDecoration(
                        color: ws.subtle,
                        borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
                      ),
                      child: Text(
                        'Liquid',
                        style: TextStyle(
                          color: ws.textMuted,
                          fontSize: WsMetrics.fsSmall,
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        const SizedBox(height: WsMetrics.space5),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final config = _config;
    return SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space6,
        WsMetrics.space5,
        WsMetrics.space6,
        WsMetrics.space5,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Agents',
            style: Theme.of(context).textTheme.titleMedium
                ?.copyWith(fontWeight: WsMetrics.fwSemibold),
          ),
          const SizedBox(height: WsMetrics.space5),
          if (config != null) ...[
            _list('Instructions', config.instructions, _Kind.instruction),
            _list('Skills', config.skills, _Kind.skill),
            _list('MCP servers', config.mcpServers, _Kind.mcp),
          ] else if (_problem == null)
            const LoadingRow(),
          if (_problem case final problem?)
            WarningNotice(problem, danger: true),
        ],
      ),
    );
  }
}

class _ItemDialog extends StatefulWidget {
  const _ItemDialog({
    required this.config,
    required this.kind,
    required this.item,
  });

  final CentralConfig config;
  final _Kind kind;
  final BridgeConfigItem item;

  @override
  State<_ItemDialog> createState() => _ItemDialogState();
}

class _ItemDialogState extends State<_ItemDialog> {
  late final _text = TextEditingController(text: widget.item.text);
  bool _editing = false;
  bool _saving = false;
  String? _problem;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  bool get _editable => !widget.item.liquid && widget.kind != _Kind.mcp;

  Future<void> _save() async {
    if (_saving) return;
    if (_text.text == widget.item.text) {
      Navigator.of(context).pop(false);
      return;
    }
    setState(() {
      _saving = true;
      _problem = null;
    });
    try {
      final saved = await switch (widget.kind) {
        _Kind.skill => widget.config.proposeSkill(
          widget.item.name,
          _text.text,
          widget.item.text,
        ),
        _ => widget.config.proposeInstruction(
          widget.item.name,
          _text.text,
          widget.item.text,
        ),
      };
      if (!mounted) return;
      if (saved) {
        Navigator.of(context).pop(true);
      } else {
        setState(() {
          _saving = false;
          _problem = 'This text changed since you opened it. Reopen it to see the new version.';
        });
      }
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _saving = false;
          _problem = 'Liquid did not save this change: $error';
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: widget.item.name,
    dismissible: !_saving,
    dismissReason: 'Wait until the change is saved',
    actions: [
      if (_editing)
        PrimaryButton(label: 'Save', onPressed: _save)
      else if (_editable)
        SecondaryButton(
          label: 'Edit',
          onPressed: () => setState(() => _editing = true),
        ),
    ],
    children: [
      if (_editing)
        TextField(
          key: const Key('config text'),
          controller: _text,
          readOnly: _saving,
          autofocus: true,
          keyboardType: TextInputType.multiline,
          maxLines: 12,
          style: monoStyle(context),
        )
      else
        Text(widget.item.text, style: monoStyle(context)),
      if (_problem case final problem?) WarningNotice(problem, danger: true),
    ],
  );
}
