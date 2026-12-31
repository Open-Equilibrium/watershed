import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/secret_box.dart';
import '../confirm.dart';
import '../controls.dart';
import '../dialog_form.dart';
import '../text.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../setting_text.dart';

class const LimitSourcesSection({super.key, required super.host})
    extends HostPane {
  @override
  State<LimitSourcesSection> createState() => _LimitSourcesSectionState();
}

class _LimitSourcesSectionState() extends HostPaneState<LimitSourcesSection> {
  late final _sources = hold(
    'usage providers',
    () => widget.host.limitSources(),
  );

  Future<void> _add(LimitSourceKind kind) async {
    final http = kind == .http;
    final (url, key, label) = (SecretInput(), SecretInput(), SecretInput());
    final added = await askForm(
      context,
      FormDialog<bool>(
        title: http ? 'Add an HTTP quota source' : 'Add a CLIProxyAPI hub',
        action: http ? 'Add source' : 'Add hub',
        doing: 'Adding…',
        wait: 'Wait until it is added',
        fields: [url, key, label],
        missing: () => url.empty
            ? 'Enter the address first'
            : !http && key.empty
            ? 'Enter the management key first'
            : null,
        send: () async {
          await queue(
            (host) => host.addLimitSource(
              kind: kind,
              label: label.empty ? null : label.controller.text.trim(),
              url: url.controller.text.trim(),
              key: key.controller.text.trim(),
            ),
          );
          return true;
        },
        failed: (error) => 'Not added. ${messageOf(error)}',
        children: (context, form) => [
          Text(
            http
                ? 'The agent host reads quotas from this address.'
                : 'Shows the quota of every Codex, Claude and Grok account '
                      'the hub pools, next to the providers of this agent '
                      'host. The key stays on the host.',
            style: DangerDialog.text(context),
          ),
          for (final (input, name, hint, secret) in [
            (
              url,
              http ? 'Endpoint URL' : 'Hub URL',
              http
                  ? 'https://quota.example.com/v1'
                  : 'https://hub.example.ts.net:8318',
              false,
            ),
            (
              key,
              http ? 'Bearer token (optional)' : 'Management key',
              null,
              true,
            ),
            (
              label,
              'Label (optional)',
              'Defaults to the host name of the address',
              false,
            ),
          ])
            Column(
              crossAxisAlignment: .stretch,
              spacing: WsMetrics.space2,
              children: [
                ExcludeSemantics(
                  child: Text(name, style: DangerDialog.text(context)),
                ),
                SecretBox(
                  input,
                  label: name,
                  hint: hint,
                  secret: secret,
                  named: input == label,
                  autofocus: input == url,
                  onSubmitted: (_) => form.submit(),
                ),
              ],
            ),
        ],
      ),
    );
    if (added == true && mounted) await _sources.read();
  }

  Future<void> _remove(SavedLimitSource source) async {
    final name = _name(source);
    final confirmed = await confirmDanger(
      context,
      cancelFirst: true,
      title: 'Remove $name?',
      action: 'Remove',
      text:
          'The saved connection and its credentials are removed from this '
          'agent host.',
    );
    if (!confirmed || !mounted) return;
    await _sources.act(
      'Could not remove $name',
      () => queue((host) => host.removeLimitSource(source.id)),
    );
  }

  static String _name(SavedLimitSource source) => source.label ?? source.url;

  static String _detail(SavedLimitSource source) => [
    switch (source.kind) {
      .cliProxy => 'CLI Proxy',
      .http => 'HTTP quota source',
    },
    if (!source.enabled) 'Disabled',
    if (source.label != null) source.url,
  ].join(' · ');

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    spacing: WsMetrics.space2,
    children: [
      SettingRow.text(
        limitSourcesText,
        control: Wrap(
          spacing: WsMetrics.space2,
          runSpacing: WsMetrics.space2,
          children: [
            SecondaryButton(
              label: 'Add hub',
              onPressed: () => unawaited(_add(.cliProxy)),
            ),
            SecondaryButton(
              label: 'Add HTTP source',
              onPressed: () => unawaited(_add(.http)),
            ),
          ],
        ),
      ),
      for (final source in _sources.value ?? const <SavedLimitSource>[])
        SettingRow(
          key: ValueKey(source.id),
          title: _name(source),
          description: _detail(source),
          control: SecondaryButton(
            label: 'Remove',
            semanticsLabel: 'Remove ${_name(source)}',
            onPressed: () => unawaited(_remove(source)),
          ),
        ),
      if (_sources.problem case final problem?)
        WarningNotice(problem, danger: true),
    ],
  );
}

const limitSourcesText = SettingText(
  'Usage providers',
  'Where else this agent host reads limits: a CLIProxyAPI hub or an HTTP '
      'quota source.',
);
