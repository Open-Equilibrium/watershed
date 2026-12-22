import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../agent/secret_box.dart';
import '../agent_hosts/agent_hosts.dart' show messageOf;
import '../controls.dart';
import '../owned_subtree.dart';
import '../rust/api/usage.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

class LimitSourcesSection extends HostPane {
  const LimitSourcesSection({super.key, required super.host});

  @override
  State<LimitSourcesSection> createState() => _LimitSourcesSectionState();
}

class _LimitSourcesSectionState extends HostPaneState<LimitSourcesSection> {
  List<BridgeSavedLimitSource>? _sources;
  String? _problem;
  var _reads = 0;

  @override
  Future<void> read() async {
    final reading = ++_reads;
    try {
      final sources = await widget.host.limitSources();
      if (!mounted || reading != _reads) return;
      setState(() {
        _sources = sources;
        _problem = null;
      });
    } on Object catch (error) {
      if (!mounted || reading != _reads) return;
      setState(() => _problem = 'Could not read the usage providers: $error');
    }
  }

  Future<void> _add(BridgeLimitSourceKind kind) async {
    final added = await showOwnedDialog<bool>(
      context: context,
      builder: (_) => AddLimitSourceDialog(
        kind: kind,
        add: ({required label, required url, required key}) => queue(
          (host) =>
              host.addLimitSource(kind: kind, label: label, url: url, key: key),
        ),
      ),
    );
    if (added == true && mounted) await read();
  }

  Future<void> _remove(BridgeSavedLimitSource source) async {
    final name = _name(source);
    final confirmed = await showOwnedDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: 'Remove $name?',
        action: 'Remove',
        children: [
          Text(
            'The saved connection and its credentials are removed from this '
            'agent host.',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    try {
      await queue((host) => host.removeLimitSource(source.id));
      if (mounted) await read();
    } on Object catch (error) {
      if (mounted) setState(() => _problem = 'Could not remove $name: $error');
    }
  }

  static String _name(BridgeSavedLimitSource source) =>
      source.label ?? source.url;

  static String _detail(BridgeSavedLimitSource source) => [
    switch (source.kind) {
      BridgeLimitSourceKind.cliProxy => 'CLI Proxy',
      BridgeLimitSourceKind.http => 'HTTP quota source',
    },
    if (!source.enabled) 'Disabled',
    if (source.label != null) source.url,
  ].join(' · ');

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: WsMetrics.space2,
    children: [
      SettingRow.text(
        limitSourcesText,
        control: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space2,
          children: [
            SecondaryButton(
              label: 'Add hub',
              onPressed: () => unawaited(_add(BridgeLimitSourceKind.cliProxy)),
            ),
            SecondaryButton(
              label: 'Add HTTP source',
              onPressed: () => unawaited(_add(BridgeLimitSourceKind.http)),
            ),
          ],
        ),
      ),
      for (final source in _sources ?? const <BridgeSavedLimitSource>[])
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
      if (_problem case final problem?) WarningNotice(problem, danger: true),
    ],
  );
}

class AddLimitSourceDialog extends StatefulWidget {
  const AddLimitSourceDialog({
    super.key,
    required this.kind,
    required this.add,
  });

  final BridgeLimitSourceKind kind;
  final Future<void> Function({
    required String? label,
    required String url,
    required String key,
  })
  add;

  @override
  State<AddLimitSourceDialog> createState() => _AddLimitSourceDialogState();
}

class _AddLimitSourceDialogState extends State<AddLimitSourceDialog> {
  final _url = SecretInput();
  final _key = SecretInput();
  final _label = SecretInput();
  String? _problem;
  var _adding = false;

  bool get _http => widget.kind == BridgeLimitSourceKind.http;

  @override
  void initState() {
    super.initState();
    afterBuild(_url.focus.requestFocus);
  }

  @override
  void dispose() {
    for (final input in [_url, _key, _label]) {
      input.dispose();
    }
    super.dispose();
  }

  String? get _missing => _url.empty
      ? 'Enter the address first'
      : !_http && _key.empty
      ? 'Enter the management key first'
      : null;

  Future<void> _add() async {
    if (_adding || _missing != null) return;
    setState(() {
      _adding = true;
      _problem = null;
    });
    final label = _label.controller.text.trim();
    try {
      await widget.add(
        label: label.isEmpty ? null : label,
        url: _url.controller.text.trim(),
        key: _key.controller.text.trim(),
      );
      if (mounted) Navigator.of(context).pop(true);
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _adding = false;
        _problem = 'Not added. ${messageOf(error)}';
      });
    }
  }

  Widget _field(
    String label,
    SecretInput input, {
    String? hint,
    bool secret = false,
  }) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: WsMetrics.space2,
    children: [
      ExcludeSemantics(child: Text(label, style: DangerDialog.text(context))),
      SecretBox(
        input,
        label: label,
        hint: hint,
        secret: secret,
        onChanged: (_) => setState(() {}),
        onSubmitted: (_) => unawaited(_add()),
      ),
    ],
  );

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: _http ? 'Add an HTTP quota source' : 'Add a CLIProxyAPI hub',
    dismissible: !_adding,
    dismissReason: 'Wait until it is added',
    actions: [
      PrimaryButton(
        label: _adding
            ? 'Adding…'
            : _http
            ? 'Add source'
            : 'Add hub',
        onPressed: _adding || _missing != null ? null : () => unawaited(_add()),
        disabledReason: _missing ?? 'Wait until it is added',
      ),
    ],
    children: [
      Text(
        _http
            ? 'The agent host reads quotas from this address.'
            : 'Shows the quota of every Codex, Claude and Grok account the hub '
                  'pools, next to the providers of this agent host. The key '
                  'stays on the host.',
        style: DangerDialog.text(context),
      ),
      _field(
        _http ? 'Endpoint URL' : 'Hub URL',
        _url,
        hint: _http
            ? 'https://quota.example.com/v1'
            : 'https://hub.example.ts.net:8318',
      ),
      _field(
        _http ? 'Bearer token (optional)' : 'Management key',
        _key,
        secret: true,
      ),
      _field(
        'Label (optional)',
        _label,
        hint: 'Defaults to the host name of the address',
      ),
      if (_problem case final problem?) WarningNotice(problem, danger: true),
    ],
  );
}

const limitSourcesText = SettingText(
  'Usage providers',
  'Where else this agent host reads limits: a CLIProxyAPI hub or an HTTP '
      'quota source.',
);
