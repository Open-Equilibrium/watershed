import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/api/provider_setup.dart';
import '../rust/api/session.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';
import 'setting_menu.dart';

const addProviderText = SettingText(
  'Add provider',
  'Add an account or configure another provider on this agent host.',
);

String unusedHomeText(BridgeUnusedHome unused) =>
    'Only the sign-in and threads in ${unused.folder} are used. Liquid '
    'manages the rest for this account, so these do not apply here: '
    '${unused.holds.join(', ')}. Add the instructions, skills and MCP servers '
    'you still need in Capabilities.';

const _codex = 'codex';
const _claude = 'claudeAgent';
const _registry = 'acpRegistry';
const _idNote = "Letters, digits, '-', or '_'.";
const _slugLength = 48;

final _id = RegExp(r'^[A-Za-z][A-Za-z0-9_-]*$');

String freeInstanceId(String driver, String label, Set<String> taken) {
  final slug = label
      .toLowerCase()
      .replaceAll(RegExp('[^a-z0-9]+'), '_')
      .replaceAll(RegExp(r'^_+|_+$'), '');
  final base =
      '${driver}_'
      '${slug.isEmpty
          ? '2'
          : slug.length > _slugLength
          ? slug.substring(0, _slugLength)
          : slug}';
  var id = base;
  for (var next = 2; taken.contains(id); next++) {
    id = '${base}_$next';
  }
  return id;
}

List<BridgeProviderStatus> addableProviders(
  Iterable<BridgeProviderStatus> statuses,
) => [
  for (final status in statuses)
    if (status.instance == status.driver && status.driver != _registry) status,
];

class AddProviderDialog extends StatefulWidget {
  const AddProviderDialog({
    super.key,
    required this.statuses,
    required this.place,
    required this.onAdd,
  });

  final List<BridgeProviderStatus> statuses;
  final String place;
  final Future<void> Function(BridgeNewProvider provider) onAdd;

  @override
  State<AddProviderDialog> createState() => _AddProviderDialogState();
}

class _AddProviderDialogState extends State<AddProviderDialog> {
  late final _drivers = addableProviders(widget.statuses);
  late final _taken = {for (final status in widget.statuses) status.instance};
  late var _driver = _drivers.first;
  final _label = TextEditingController();
  final _instance = TextEditingController();
  final _home = TextEditingController();
  final _shadowHome = TextEditingController();
  final _labelFocus = FocusNode(debugLabel: 'Provider label');
  var _ownId = false;
  var _adding = false;
  String? _idProblem;
  String? _problem;

  bool get _hasHome => const {_codex, _claude}.contains(_driver.driver);

  bool get _anotherAccount =>
      _hasHome &&
      widget.statuses.any(
        (status) =>
            status.driver == _driver.driver &&
            (status.setup?.signedIn ?? false),
      );

  @override
  void initState() {
    super.initState();
    _nameId();
    afterBuild(_labelFocus.requestFocus);
  }

  @override
  void dispose() {
    for (final field in [_label, _instance, _home, _shadowHome]) {
      field.dispose();
    }
    _labelFocus.dispose();
    super.dispose();
  }

  void _nameId() {
    if (!_ownId) {
      _instance.text = freeInstanceId(_driver.driver, _label.text, _taken);
    }
  }

  void _choose(BridgeProviderStatus driver) => setState(() {
    _driver = driver;
    _home.clear();
    _shadowHome.clear();
    _nameId();
  });

  Future<void> _add() async {
    if (_adding) return;
    final id = _instance.text.trim();
    if (!_id.hasMatch(id)) {
      setState(() => _idProblem = _idNote);
      return;
    }
    String? filled(TextEditingController field) {
      final text = field.text.trim();
      return text.isEmpty ? null : text;
    }

    setState(() {
      _adding = true;
      _idProblem = null;
      _problem = null;
    });
    try {
      await widget.onAdd(
        BridgeNewProvider(
          instance: id,
          driver: _driver.driver,
          name: filled(_label),
          home: filled(_home),
          shadowHome: filled(_shadowHome),
        ),
      );
      if (mounted) Navigator.of(context).pop();
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _adding = false;
          _problem = '$error';
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: 'Add provider',
    actions: [
      PrimaryButton(
        label: 'Add instance',
        onPressed: _adding ? null : () => unawaited(_add()),
        disabledReason: 'Wait until the instance is added',
      ),
    ],
    children: [
      Text(
        'Add an account or configure a provider on ${widget.place}.',
        style: DangerDialog.text(context),
      ),
      Row(
        children: [
          const Expanded(child: Text('Provider')),
          SettingMenu(
            title: 'Provider',
            shown: _driver.name,
            entries: (choose) => [
              for (final driver in _drivers)
                MenuRow(
                  label: driver.name,
                  checked: driver == _driver,
                  onTap: () => choose(() => _choose(driver)),
                ),
            ],
          ),
        ],
      ),
      if (_anotherAccount)
        WarningNotice(
          'We do not recommend managing multiple ${_driver.name} accounts.',
        ),
      TextField(
        controller: _label,
        focusNode: _labelFocus,
        onChanged: (_) => setState(_nameId),
        decoration: const InputDecoration(
          labelText: 'Label',
          hintText: 'e.g. Work',
          helperText: 'Shown in the provider list.',
        ),
      ),
      TextField(
        controller: _instance,
        onChanged: (_) => _ownId = true,
        decoration: InputDecoration(
          labelText: 'Instance ID',
          helperText: _idProblem == null ? _idNote : null,
          errorText: _idProblem,
        ),
      ),
      if (_hasHome)
        TextField(
          controller: _home,
          decoration: InputDecoration(
            labelText: _driver.driver == _codex
                ? 'CODEX_HOME path'
                : 'CLAUDE_CONFIG_DIR path',
            hintText: _driver.driver == _codex ? '~/.codex' : '~/.claude',
            helperText:
                'Holds this account\'s sign-in and threads. Its settings, '
                'instructions and skills are not used.',
            helperMaxLines: 2,
          ),
        ),
      if (_driver.driver == _codex)
        TextField(
          controller: _shadowHome,
          decoration: const InputDecoration(
            labelText: 'Shadow home path',
            hintText: '~/.codex-t3/personal',
            helperText:
                'Account-specific Codex home. Keeps auth.json separate while '
                'sharing state from CODEX_HOME.',
            helperMaxLines: 2,
          ),
        ),
      if (_problem case final problem?) WarningNotice(problem, danger: true),
    ],
  );
}

class CustomModels extends StatefulWidget {
  const CustomModels({
    super.key,
    required this.models,
    required this.onAdd,
    required this.onRemove,
  });

  final List<String> models;
  final ValueChanged<String> onAdd;
  final ValueChanged<String> onRemove;

  @override
  State<CustomModels> createState() => _CustomModelsState();
}

class _CustomModelsState extends State<CustomModels> {
  var _adding = false;

  void _add(String text) {
    setState(() => _adding = false);
    final model = text.trim();
    if (model.isNotEmpty) widget.onAdd(model);
  }

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: WsMetrics.space2,
    runSpacing: WsMetrics.space2,
    crossAxisAlignment: WrapCrossAlignment.center,
    children: [
      if (widget.models.isNotEmpty) ...[
        Text('Custom models', style: smallStyle(context.ws.textMuted)),
        ChipRow(
          items: widget.models,
          label: (model) => model,
          removeTooltip: 'Remove custom model',
          onRemove: widget.onRemove,
        ),
      ],
      if (_adding)
        SizedBox(
          width: 240,
          child: TextField(
            autofocus: true,
            onSubmitted: _add,
            onTapOutside: (_) => setState(() => _adding = false),
            decoration: const InputDecoration(
              hintText: 'Model ID',
              isDense: true,
            ),
          ),
        )
      else
        Transform.translate(
          offset: Offset(widget.models.isEmpty ? -buttonPadding : 0, 0),
          child: GhostButton(
            label: 'Add custom model',
            focusable: true,
            onPressed: () => setState(() => _adding = true),
          ),
        ),
    ],
  );
}
