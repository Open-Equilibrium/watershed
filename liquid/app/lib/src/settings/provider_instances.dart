import 'dart:async';

import 'package:flutter/material.dart';

import '../pasted_keys/name_text.dart';

import '../controls.dart';
import '../finishing.dart';
import 'host_settings_pane.dart';
import '../dialog_form.dart';
import '../menu.dart';
import '../rust/api/provider_setup.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../setting_text.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'setting_menu.dart';

const addProviderText = SettingText(
  'Add provider',
  'Add an account or configure another provider on this agent host.',
);

String unusedHomeText(UnusedHome unused) =>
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

List<ProviderStatus> addableProviders(Iterable<ProviderStatus> statuses) => [
  for (final status in statuses)
    if (status.instance == status.driver && status.driver != _registry) status,
];

Future<bool?> askProvider(
  BuildContext context, {
  required List<ProviderStatus> statuses,
  required String place,
  required Future<void> Function(BridgeNewProvider provider) onAdd,
}) {
  final drivers = addableProviders(statuses);
  final taken = {for (final status in statuses) status.instance};
  var driver = drivers.first;
  final label = TextEditingController();
  final instance = TextEditingController();
  final home = TextEditingController();
  final shadowHome = TextEditingController();
  var named = '';

  void nameId() {
    if (instance.text != named) return;
    named = freeInstanceId(driver.driver, label.text, taken);
    if (instance.text != named) instance.text = named;
  }

  String? filled(TextEditingController field) {
    final text = field.text.trim();
    return text.isEmpty ? null : text;
  }

  bool wrongId() => !_id.hasMatch(instance.text.trim());

  nameId();
  label.addListener(nameId);
  return askForm<bool>(
    context,
    FormDialog(
      title: 'Add provider',
      action: 'Add instance',
      wait: 'Wait until the instance is added',
      fields: [label, instance, home, shadowHome],
      wrong: () => wrongId() ? _idNote : null,
      send: () async {
        await onAdd(
          BridgeNewProvider(
            instance: instance.text.trim(),
            driver: driver.driver,
            name: filled(label),
            home: filled(home),
            shadowHome: filled(shadowHome),
          ),
        );
        return true;
      },
      children: (context, form) {
        final codex = driver.driver == _codex;
        final hasHome = codex || driver.driver == _claude;
        return [
          Text(
            'Add an account or configure a provider on $place.',
            style: DangerDialog.text(context),
          ),
          Row(
            children: [
              const Expanded(child: Text('Provider')),
              SettingMenu(
                title: 'Provider',
                shown: driver.name,
                entries: (choose) => [
                  for (final offered in drivers)
                    MenuRow(
                      label: offered.name,
                      checked: offered == driver,
                      onTap: () => choose(() {
                        driver = offered;
                        home.clear();
                        shadowHome.clear();
                        nameId();
                        form.changed();
                      }),
                    ),
                ],
              ),
            ],
          ),
          if (hasHome &&
              statuses.any(
                (status) =>
                    status.driver == driver.driver &&
                    (status.setup?.signedIn ?? false),
              ))
            WarningNotice(
              'We do not recommend managing multiple ${driver.name} accounts.',
            ),
          NameText(
            controller: label,
            autofocus: true,
            decoration: const InputDecoration(
              labelText: 'Label',
              hintText: 'e.g. Work',
              helperText: 'Shown in the provider list.',
            ),
          ),
          NameText(
            controller: instance,
            decoration: InputDecoration(
              labelText: 'Instance ID',
              helperText: form.problem == _idNote ? null : _idNote,
            ),
          ),
          if (hasHome)
            TextField(
              controller: home,
              decoration: InputDecoration(
                labelText: codex ? 'CODEX_HOME path' : 'CLAUDE_CONFIG_DIR path',
                hintText: codex ? '~/.codex' : '~/.claude',
                helperText:
                    'Holds this account\'s sign-in and threads. Its settings, '
                    'instructions and skills are not used.',
                helperMaxLines: 2,
              ),
            ),
          if (codex)
            TextField(
              controller: shadowHome,
              decoration: const InputDecoration(
                labelText: 'Shadow home path',
                hintText: '~/.codex-t3/personal',
                helperText:
                    'Account-specific Codex home. Keeps auth.json separate '
                    'while sharing state from CODEX_HOME.',
                helperMaxLines: 2,
              ),
            ),
        ];
      },
    ),
  );
}

class const CustomModels({
  super.key,
  required final List<String> models,
  required final Future<bool> Function(String) onAdd,
  required final ValueChanged<String> onRemove,
}) extends StatefulWidget {
  @override
  State<CustomModels> createState() => _CustomModelsState();
}

class _CustomModelsState() extends State<CustomModels> {
  var _adding = false;

  Future<bool> _add(String text) async {
    final model = text.trim();
    if (model.isNotEmpty && !await widget.onAdd(model)) return false;
    if (mounted) setState(() => _adding = false);
    return true;
  }

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: WsMetrics.space2,
    runSpacing: WsMetrics.space2,
    crossAxisAlignment: .center,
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
          child: BlurEdit(
            finishing: SettingsFocus.saves(context),
            value: '',
            save: _add,
            builder: (text, focus) => Focus(
              canRequestFocus: false,
              skipTraversal: true,
              onFocusChange: (on) {
                if (!on && text.text.trim().isEmpty) {
                  setState(() => _adding = false);
                }
              },
              child: TextField(
                controller: text,
                focusNode: focus,
                autofocus: true,
                decoration: const InputDecoration(
                  hintText: 'Model ID',
                  isDense: true,
                ),
              ),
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
