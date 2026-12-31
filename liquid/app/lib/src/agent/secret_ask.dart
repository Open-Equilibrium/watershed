import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../link_address.dart';
import '../owns.dart';
import '../rust/api/events.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_ask.dart';
import 'secret_box.dart';
import 'secured_key.dart';
import 'session_menus.dart';
import 'thread_asks.dart';

final _variableName = RegExp(r'^[A-Z][A-Z0-9_]*$');

const _roomForPrefix = 400.0;

class SecretAsk(
  final SessionState state,
  final ThreadSession thread,
  final BridgeRequest request,
) extends StatefulWidget with AskCard {
  this : super(key: ObjectKey(request));

  @override
  AskHead get head => thread.headed(
    state,
    request.id,
    LucideIcons.keyRound,
    request.secret!.label,
  );

  @override
  State<SecretAsk> createState() => _SecretAskState();
}

class _SecretAskState() extends State<SecretAsk> with Owns {
  final _card = GlobalKey<AgentAskCardState>();
  late final List<_Input> _inputs = [
    for (final field in _secret.fields) own(_Input(field)),
  ];

  BridgeSecretRequest get _secret => widget.request.secret!;

  @override
  void initState() {
    super.initState();
    widget.thread.secretFields.add(_fill);
  }

  @override
  void dispose() {
    widget.thread.secretFields.remove(_fill);
    super.dispose();
  }

  bool _fill(String value) {
    if (_card.currentState?.sending ?? true) return false;
    final empty = _inputs
        .where((input) => input.field.secret && input.empty)
        .firstOrNull;
    if (empty == null) return false;
    setState(() => empty.controller.text = value);
    empty.focus.requestFocus();
    return true;
  }

  Future<String?> _end(Future<String?> Function() send) async {
    final failure = await send();
    if (failure == null && mounted) {
      for (final input in _inputs) {
        input.forget();
      }
    }
    return failure;
  }

  @override
  Widget build(BuildContext context) {
    final SecretAsk(:state, :thread, :request, :head) = widget;
    final missing = _inputs.any(
      (input) => input.empty && !input.field.optional,
    );
    return GestureDetector(
      excludeFromSemantics: true,
      onTap: () => _inputs
          .where((input) => input.empty)
          .firstOrNull
          ?.focus
          .requestFocus(),
      child: AgentAskCard(
        key: _card,
        head,
        AgentAsk(
          host: state.hostNameOf(thread.address),
          box: [
            _reason(context),
            if (_inputs.length == 1)
              LayoutBuilder(
                builder: (context, space) => _box(
                  _inputs.single,
                  prefixed: space.maxWidth > _roomForPrefix,
                ),
              )
            else
              for (final input in _inputs)
                Column(
                  crossAxisAlignment: .stretch,
                  spacing: WsMetrics.space1,
                  children: [
                    Text(input.label, style: smallStyle(context.ws.textMuted)),
                    _box(input),
                  ],
                ),
          ],
          then: _secret.file
              ? '${secretFileNote(many: _inputs.length > 1)}.'
              : 'Stored securely, never shown to the agent.',
          lasting: _secret.file,
          refusal: AskAnswer(
            'Decline',
            (_) => _end(() => thread.declineSecret(request)),
          ),
          main: AskAnswer(
            'Save securely',
            blocked: missing
                ? 'Enter every value'
                : _inputs.every((input) => input.empty)
                ? 'Enter at least one value'
                : null,
            (_) => _end(
              () => thread.answerSecret(request, {
                for (final input in _inputs)
                  input.field.name: input.controller.text,
              }),
            ),
          ),
        ),
      ),
    );
  }

  Widget _reason(BuildContext context) => Text.rich(
    TextSpan(
      style: compactStyle(context.ws.textMuted),
      children: [
        TextSpan(text: '“${_secret.reason}”'),
        if (_secret.url case final url?) ...[
          const TextSpan(text: ' '),
          WidgetSpan(
            alignment: .middle,
            child: LinkAddress(
              url: url,
              onOpen: canOpenInBrowser(url)
                  ? () => unawaited(openInBrowser(widget.state, url))
                  : null,
            ),
          ),
        ],
      ],
    ),
  );

  Widget _box(_Input input, {bool prefixed = false}) {
    final field = input.field;
    return Builder(
      builder: (context) => SecretBox(
        input,
        label: input.label,
        hint: field.placeholder ?? (field.secret ? 'Paste the secret' : null),
        prefix: prefixed && _variableName.hasMatch(field.label)
            ? field.label
            : null,
        secret: field.secret,
        shown: input.shown,
        onChanged: (_) => setState(() {}),
        onSubmitted: (_) => AgentAskCard.submit(context),
        trailing: field.secret
            ? Semantics(
                toggled: input.shown,
                child: LiquidIconButton(
                  icon: input.shown ? LucideIcons.eyeOff : LucideIcons.eye,
                  tooltip: 'Show ${field.label}',
                  onPressed: () => setState(() => input.shown = !input.shown),
                ),
              )
            : null,
      ),
    );
  }
}

class _Input(final BridgeSecretField field) extends SecretInput {
  bool shown = false;

  String get label =>
      field.optional ? '${field.label} (optional)' : field.label;
}
