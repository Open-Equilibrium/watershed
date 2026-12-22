import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../entry_switch.dart';
import '../owned_subtree.dart';
import '../rust/api/usage.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'provider_mark.dart';
import 'usage_providers.dart';

typedef UsageAccessPrompt = ({
  String? host,
  String? environment,
  String label,
  String instance,
  String driver,
  String name,
});

UsageAccessPrompt usageAccessPrompt(
  SessionState state,
  String? host,
  BridgeUsageAccessRequest request,
) => (
  host: host,
  environment: state.environmentOf(host),
  label: state.hostNameOf(host),
  instance: request.instance,
  driver: request.driver,
  name: request.name ?? driverName(request.driver),
);

UsageAccessChange usageAccessChange(UsageAccessPrompt prompt) => (
  host: prompt.host,
  environment: prompt.environment,
  instance: prompt.instance,
);

String usageAccessReads(String driver) => switch (driver) {
  'claudeAgent' || 'grok' || 'antigravity' => 'Session history and sign-in',
  'opencode' => 'Usage database and Go key',
  'cursor' => 'Account usage from Cursor',
  _ => 'Session history',
};

String usageAccessDetail(String driver) => switch (driver) {
  'claudeAgent' =>
    'Reads its session history, and its sign-in to match limits to your '
        'account and ask Anthropic for your reset credits.',
  'opencode' =>
    'Reads its usage database, and its Go key to ask OpenCode for your Go '
        'limits.',
  'antigravity' =>
    'Reads its conversation history, and its sign-in to ask Google for your '
        'limits.',
  'cursor' =>
    'Asks Grok Build for your account\'s usage, using the API key you gave '
        'T3 Code.',
  _ => 'Reads its session history.',
};

typedef _Parts = Widget Function(
  BuildContext context,
  List<Widget> rows,
  List<Widget> actions,
);

class _UsageAccessChoices extends StatefulWidget {
  const _UsageAccessChoices({
    required this.state,
    required this.prompts,
    required this.onSaved,
    required this.builder,
  });

  final SessionState state;
  final List<UsageAccessPrompt> prompts;
  final void Function(List<UsageAccessPrompt> saved) onSaved;
  final _Parts builder;

  @override
  State<_UsageAccessChoices> createState() => _UsageAccessChoicesState();
}

class _UsageAccessChoicesState extends State<_UsageAccessChoices> {
  final _declined = <(String?, String)>{};
  var _saving = false;

  static (String?, String) _key(UsageAccessPrompt prompt) =>
      (prompt.environment ?? prompt.host, prompt.instance);

  bool _chosen(UsageAccessPrompt prompt) => !_declined.contains(_key(prompt));

  Future<void> _answer({required bool allow}) async {
    if (_saving) return;
    setState(() => _saving = true);
    final prompts = widget.prompts;
    final saved = <UsageAccessPrompt>[];
    final kept = <String>[];
    Object? failure;
    await Future.wait([
      for (final prompt in prompts)
        () async {
          try {
            final stored = await widget.state
                .liveHost(prompt.host, prompt.environment)
                .answerUsageAccess(
                  prompt.instance,
                  allowed: allow && _chosen(prompt),
                );
            saved.add(prompt);
            if (!stored) kept.add(prompt.name);
          } on Object catch (error) {
            failure ??= error;
          }
        }(),
    ]);
    if (kept.isNotEmpty) {
      widget.state.notify(
        NoticeLevel.warning,
        'Usage access was already answered for ${kept.join(', ')} and stays '
        'as it was. Settings › Providers changes it.',
      );
    }
    if (failure case final failure?) {
      widget.state.notify(
        NoticeLevel.error,
        'Could not save usage access: $failure',
      );
    }
    if (mounted) setState(() => _saving = false);
    if (saved.isNotEmpty) widget.onSaved(saved);
  }

  List<Widget> _rows(BuildContext context) {
    final ws = context.ws;
    final hosts = {for (final prompt in widget.prompts) prompt.host};
    return [
      for (final host in hosts)
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: WsMetrics.space2,
          children: [
            if (hosts.length > 1)
              Text(
                widget.prompts.firstWhere((p) => p.host == host).label,
                style: smallStyle(ws.textMuted, WsMetrics.fwMedium),
              ),
            DecoratedBox(
              decoration: roundedBox(null, border: ws.border),
              child: Column(
                children: [
                  for (final prompt in widget.prompts)
                    if (prompt.host == host) _row(context, prompt),
                ],
              ),
            ),
          ],
        ),
    ];
  }

  Widget _row(BuildContext context, UsageAccessPrompt prompt) {
    final ws = context.ws;
    final reads = usageAccessReads(prompt.driver);
    return Padding(
      padding: const EdgeInsets.all(WsMetrics.space3),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          ProviderMark(instance: prompt.driver, name: prompt.name),
          Expanded(
            child: ExcludeSemantics(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    prompt.name,
                    style: compactStyle(ws.text, WsMetrics.fwMedium),
                  ),
                  Text(reads, style: smallStyle(ws.textMuted)),
                ],
              ),
            ),
          ),
          EntrySwitch(
            name: prompt.name,
            label: prompt.name,
            note: reads,
            on: _chosen(prompt),
            markOnly: true,
            onChanged: _saving
                ? null
                : (on) => setState(
                    () => on
                        ? _declined.remove(_key(prompt))
                        : _declined.add(_key(prompt)),
                  ),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final none = !widget.prompts.any(_chosen);
    final blocked = _saving
        ? 'Saving…'
        : none
        ? 'Pick at least one agent'
        : null;
    return widget.builder(context, _rows(context), [
      Builder(
        builder: (context) => PrimaryButton(
          label: 'Allow',
          focusable: true,
          onPressed: blocked == null
              ? () => unawaited(_answer(allow: true))
              : null,
          disabledReason: blocked,
        ),
      ),
      SecondaryButton(
        label: "Don't allow",
        focusable: true,
        onPressed: _saving ? null : () => unawaited(_answer(allow: false)),
        disabledReason: _saving ? 'Saving…' : null,
      ),
    ]);
  }
}

const _title = 'Show agent usage?';
const _intro =
    'The agent host reads these from each agent, system-wide. Pick which '
    'agents to allow.';

class UsageAccessQuestion extends StatelessWidget {
  const UsageAccessQuestion({
    super.key,
    required this.state,
    required this.prompts,
    required this.onSaved,
  });

  final SessionState state;
  final List<UsageAccessPrompt> prompts;
  final void Function(List<UsageAccessPrompt> saved) onSaved;

  @override
  Widget build(BuildContext context) => Center(
    child: SingleChildScrollView(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 384),
        child: _UsageAccessChoices(
          state: state,
          prompts: prompts,
          onSaved: onSaved,
          builder: (context, rows, actions) => Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: WsMetrics.space5,
            children: [
              Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: WsMetrics.space1,
                children: [
                  Text(
                    _title,
                    style: Theme.of(context).textTheme.titleMedium
                        ?.copyWith(fontWeight: WsMetrics.fwSemibold),
                  ),
                  Text(_intro, style: compactStyle(context.ws.textMuted)),
                ],
              ),
              ...rows,
              Row(
                mainAxisAlignment: MainAxisAlignment.end,
                spacing: WsMetrics.space2,
                children: actions.reversed.toList(),
              ),
            ],
          ),
        ),
      ),
    ),
  );
}

Future<void> askUsageAccess(
  BuildContext context,
  SessionState state,
  UsageAccessPrompt prompt, {
  required VoidCallback onSaved,
}) => showOwnedDialog<void>(
  context: context,
  builder: (context) => _UsageAccessChoices(
    state: state,
    prompts: [prompt],
    onSaved: (_) {
      if (context.mounted) Navigator.of(context).pop();
      onSaved();
    },
    builder: (context, rows, actions) => ActionDialog(
      title: _title,
      actions: actions,
      children: [
        Text(_intro, style: compactStyle(context.ws.textMuted)),
        ...rows,
      ],
    ),
  ),
);
