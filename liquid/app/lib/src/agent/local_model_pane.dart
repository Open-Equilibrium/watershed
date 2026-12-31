import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/local_model.dart';
import '../setting_text.dart';
import '../settings/host_settings_pane.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/local_model.dart';
import '../workspace/local_model_status.dart';
import '../workspace/lookup.dart' show titled;
import '../workspace/section/section_links.dart' show Links;
import '../workspace/workspace_state.dart';

const localModelTexts = [
  SettingText(
    'Local model',
    'Fills in fields with AI on this computer and sends your rows nowhere.',
  ),
];

class const LocalModelPane({
  super.key,
  required final WorkspaceState state,
  required final ValueChanged<String> onAutomation,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([state.localModel, state.automations]),
    builder: (context, _) {
      final local = state.localModel;
      final model = local.model;
      if (model == null) {
        return const SettingsPane(title: 'Local model', children: []);
      }
      final ws = context.ws;
      final muted = compactStyle(ws.textMuted);
      return SettingsPane(
        title: 'Local model',
        children: [
          Text(
            'Suggests values for fields, such as the priority of a ticket. It '
            'can be wrong. It works on $thisComputer and sends your rows '
            'nowhere.',
            style: muted,
          ),
          const SizedBox(height: WsMetrics.space5),
          _Status(
            modelStatus(
              local,
              model,
              onRemove: () => unawaited(removeLocalModel(context, local)),
            ),
            users: [
              if (model.ready)
                for (final user in local.users) (user.id, user.setup.name),
            ],
            onUser: onAutomation,
          ),
          const SettingsSectionTitle('What it needs'),
          ..._needs(model, muted),
          const SizedBox(height: WsMetrics.space3),
          const SettingsSectionTitle('What uses it'),
          _Fact(
            'Automations',
            Text('The step “Fill in fields with AI”', style: muted),
          ),
          _Fact(
            'Tables',
            Text(
              'Hold back rows from outside that look suspicious, before that '
              'step or an agent uses them',
              style: muted,
            ),
          ),
        ],
      );
    },
  );

  List<Widget> _needs(BridgeLocalModel model, TextStyle muted) => [
    _Fact(
      'Space',
      Text(
        '${gigabytes(model.bytes)}, downloaded once from ${model.source}',
        style: muted,
      ),
    ),
    _Fact(
      'Memory',
      Text(
        'About ${memoryOf(model.memory)} while it works. Free again a few '
        'minutes after the last row.',
        style: muted,
      ),
    ),
    _Fact(
      'Internet',
      Text(
        'Only for the download. The values it fills in are synced like the '
        'ones you enter.',
        style: muted,
      ),
    ),
    _Fact(
      'Model',
      Wrap(
        spacing: WsMetrics.space2,
        crossAxisAlignment: .center,
        children: [
          Text(
            '${model.name} by ${model.maker}, ${model.license} license',
            style: muted,
          ),
          _TextLink(
            'Show license',
            () => unawaited(Links.open(model.licenseUrl)),
          ),
        ],
      ),
    ),
  ];
}

class const _TextLink(final String label, final VoidCallback onTap)
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    link: true,
    child: InkWell(
      onTap: onTap,
      child: Text(label, style: compactStyle(context.ws.accent)),
    ),
  );
}

class const _Fact(final String label, final Widget value)
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .only(bottom: WsMetrics.space2),
    child: Row(
      crossAxisAlignment: .start,
      children: [
        SizedBox(
          width: 120,
          child: Text(label, style: compactStyle(context.ws.text)),
        ),
        Expanded(child: value),
      ],
    ),
  );
}

class const _Status(
  final ModelStatus status, {
  required final List<(String, String)> users,
  required final ValueChanged<String> onUser,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = compactStyle(ws.textMuted);
    return Padding(
      padding: const .only(bottom: WsMetrics.space5),
      child: Column(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space3,
        children: [
          Wrap(
            alignment: .spaceBetween,
            crossAxisAlignment: .center,
            spacing: WsMetrics.space5,
            runSpacing: WsMetrics.space3,
            children: [
              Column(
                crossAxisAlignment: .start,
                children: [
                  Row(
                    mainAxisSize: .min,
                    spacing: WsMetrics.space2,
                    children: [
                      if (status.warns)
                        Icon(
                          LucideIcons.triangleAlert,
                          size: 14,
                          color: ws.warning,
                        ),
                      Flexible(
                        child: Text(
                          status.title,
                          key: const Key('model status'),
                          style: const TextStyle(
                            fontWeight: WsMetrics.fwMedium,
                          ),
                        ),
                      ),
                    ],
                  ),
                  Text(status.text, style: muted),
                  if (users.isNotEmpty)
                    Wrap(
                      spacing: WsMetrics.space2,
                      children: [
                        Text('Used by', style: muted),
                        for (final (id, name) in users)
                          _TextLink(titled(name), () => onUser(id)),
                      ],
                    ),
                ],
              ),
              if (status.acts.isNotEmpty) ModelButtons(status.acts),
            ],
          ),
          if (status.bar case final done?)
            ClipRRect(
              borderRadius: .circular(WsMetrics.radius),
              child: LinearProgressIndicator(
                value: done,
                minHeight: 4,
                color: ws.accent,
                backgroundColor: ws.subtle,
              ),
            ),
        ],
      ),
    );
  }
}
