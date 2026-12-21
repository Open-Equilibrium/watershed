import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/events.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_menus.dart';

final _variableName = RegExp(r'^[A-Z][A-Z0-9_]*$');

const _storedNote = 'Stored securely, never shown to the agent';
const _fileNote =
    'Kept out of chat, in private files this agent’s commands can read for 24 hours';
const _failure = 'Could not answer the request. Try again.';

enum _Settled { saved, declined, ended }

class SecretCard extends StatefulWidget {
  const SecretCard({super.key, required this.state, required this.request});

  final SessionState state;
  final BridgeRequest request;

  @override
  State<SecretCard> createState() => _SecretCardState();
}

class _SecretCardState extends State<SecretCard> {
  late final ThreadSession _thread = widget.state.thread;
  late final List<_Input> _inputs = [
    for (final field in widget.request.secret!.fields) _Input(field),
  ];
  final _save = FocusNode(debugLabel: 'save secret');
  final _decline = FocusNode(debugLabel: 'decline secret');
  _Settled? _settled;
  bool _saving = false;
  bool _failed = false;

  BridgeSecretRequest get _secret => widget.request.secret!;

  bool get _pending => _thread.secretRequest.value?.id == widget.request.id;

  bool get _missing =>
      _inputs.any((input) => input.empty && !input.field.optional);

  bool get _ready => !_missing && _inputs.any((input) => !input.empty);

  @override
  void initState() {
    super.initState();
    _thread.secretRequest.addListener(_changed);
  }

  @override
  void dispose() {
    _thread.secretRequest.removeListener(_changed);
    for (final input in _inputs) {
      input.dispose();
    }
    _save.dispose();
    _decline.dispose();
    super.dispose();
  }

  void _changed() {
    if (!_pending && !_saving && _settled == null) _forget();
  }

  void _forget() {
    for (final input in _inputs) {
      input.controller.clear();
    }
  }

  void _focusEmpty() {
    for (final input in _inputs) {
      if (input.empty) {
        input.focus.requestFocus();
        return;
      }
    }
  }

  Future<void> _answer() async {
    if (_saving || !_ready) return;
    setState(() {
      _saving = true;
      _failed = false;
    });
    final values = {
      for (final input in _inputs) input.field.name: input.controller.text,
    };
    _finish(await _thread.answerSecret(widget.request, values), _Settled.saved);
  }

  Future<void> _refuse() async {
    if (_saving) return;
    setState(() {
      _saving = true;
      _failed = false;
    });
    _finish(await _thread.declineSecret(widget.request), _Settled.declined);
  }

  void _finish(bool done, _Settled outcome) {
    if (!mounted) return;
    setState(() {
      _saving = false;
      _failed = !done;
      if (done) {
        _settled = outcome;
        _forget();
      }
    });
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _thread.secretRequest,
    builder: (context, _) {
      final ended = !_pending && !_saving;
      final settled = _settled ?? (ended ? _Settled.ended : null);
      return settled == null ? _form(context) : _line(context, settled);
    },
  );

  Widget _form(BuildContext context) {
    final ws = context.ws;
    final single = _inputs.length == 1;
    return GestureDetector(
      onTap: _focusEmpty,
      child: Container(
        padding: const EdgeInsets.all(WsMetrics.space1),
        decoration: BoxDecoration(
          color: ws.subtle,
          borderRadius: BorderRadius.circular(WsMetrics.radius),
          border: Border.all(color: ws.border),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _header(ws),
            Container(
              padding: const EdgeInsets.all(WsMetrics.space3),
              decoration: BoxDecoration(
                color: ws.card,
                borderRadius: BorderRadius.circular(WsMetrics.radius),
                border: Border.all(color: ws.border),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: WsMetrics.space3,
                children: [
                  _reason(ws),
                  if (single)
                    Row(
                      spacing: WsMetrics.space2,
                      children: [
                        Expanded(
                          child: _box(context, _inputs.single, prefixed: true),
                        ),
                        ..._buttons(),
                      ],
                    )
                  else ...[
                    for (final input in _inputs)
                      Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: WsMetrics.space1,
                        children: [
                          Text(
                            input.label,
                            style: TextStyle(
                              color: ws.textMuted,
                              fontSize: WsMetrics.fsSmall,
                              fontWeight: WsMetrics.fwMedium,
                            ),
                          ),
                          _box(context, input),
                        ],
                      ),
                    Row(
                      mainAxisAlignment: MainAxisAlignment.end,
                      spacing: WsMetrics.space2,
                      children: _buttons(),
                    ),
                  ],
                  if (_failed)
                    Semantics(
                      liveRegion: true,
                      child: Text(
                        _failure,
                        style: TextStyle(
                          color: ws.danger,
                          fontSize: WsMetrics.fsSmall,
                          height: WsMetrics.lhSmall / WsMetrics.fsSmall,
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _header(WsPalette ws) => Padding(
    padding: const EdgeInsets.symmetric(
      horizontal: WsMetrics.space3,
      vertical: WsMetrics.space2,
    ),
    child: Row(
      spacing: WsMetrics.space3,
      children: [
        Icon(LucideIcons.keyRound, size: WsMetrics.iconSm, color: ws.warning),
        Flexible(
          child: Text(
            _secret.label,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              color: ws.text,
              fontSize: WsMetrics.fsUi,
              fontWeight: WsMetrics.fwMedium,
            ),
          ),
        ),
        Flexible(
          child: Row(
            mainAxisAlignment: MainAxisAlignment.end,
            spacing: WsMetrics.space2,
            children: [
              Icon(
                LucideIcons.shieldCheck,
                size: WsMetrics.iconSm,
                color: ws.textMuted,
              ),
              Flexible(
                child: Text(
                  _secret.file ? _fileNote : _storedNote,
                  textAlign: TextAlign.end,
                  style: TextStyle(
                    color: ws.textMuted,
                    fontSize: WsMetrics.fsSmall,
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    ),
  );

  Widget _reason(WsPalette ws) => Text.rich(
    TextSpan(
      style: TextStyle(
        color: ws.textMuted,
        fontSize: WsMetrics.fsUi,
        height: WsMetrics.lhUi / WsMetrics.fsUi,
      ),
      children: [
        TextSpan(text: _secret.reason),
        if (_secret.url case final url?) ...[
          const TextSpan(text: ' '),
          WidgetSpan(
            alignment: PlaceholderAlignment.middle,
            child: _Link(state: widget.state, url: url),
          ),
        ],
      ],
    ),
  );

  Widget _box(BuildContext context, _Input input, {bool prefixed = false}) {
    final ws = context.ws;
    final field = input.field;
    final prefix = prefixed && _variableName.hasMatch(field.label)
        ? field.label
        : null;
    final obscured = field.secret && !input.shown;
    return Container(
      height: WsMetrics.sizeButton,
      decoration: BoxDecoration(
        color: ws.card,
        borderRadius: BorderRadius.circular(WsMetrics.radius),
        border: Border.all(color: ws.borderStrong),
      ),
      child: Row(
        children: [
          if (prefix != null)
            Container(
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
              decoration: BoxDecoration(
                border: Border(right: BorderSide(color: ws.border)),
              ),
              child: Text(
                prefix,
                style: monoStyle(context, color: ws.textMuted),
              ),
            ),
          Expanded(
            child: Padding(
              padding: EdgeInsets.symmetric(
                horizontal: prefix == null
                    ? WsMetrics.space3
                    : WsMetrics.space2,
              ),
              child: Semantics(
                label: input.label,
                child: TextField(
                  controller: input.controller,
                  focusNode: input.focus,
                  obscureText: obscured,
                  enableSuggestions: !field.secret,
                  autocorrect: false,
                  textInputAction: TextInputAction.done,
                  style: TextStyle(color: ws.text, fontSize: WsMetrics.fsUi),
                  decoration: InputDecoration(
                    isCollapsed: true,
                    border: InputBorder.none,
                    hintText:
                        field.placeholder ??
                        (field.secret ? 'Paste the secret' : null),
                    hintStyle: TextStyle(
                      color: ws.textPlaceholder,
                      fontSize: WsMetrics.fsUi,
                    ),
                  ),
                  onChanged: (_) => setState(() {}),
                  onSubmitted: (_) {
                    if (_ready) unawaited(_answer());
                  },
                ),
              ),
            ),
          ),
          if (field.secret)
            Semantics(
              toggled: input.shown,
              child: LiquidIconButton(
                icon: input.shown ? LucideIcons.eyeOff : LucideIcons.eye,
                tooltip: 'Show ${field.label}',
                onPressed: () => setState(() => input.shown = !input.shown),
              ),
            ),
        ],
      ),
    );
  }

  List<Widget> _buttons() => [
    PrimaryButton(
      label: 'Save securely',
      focusNode: _save,
      onPressed: _ready && !_saving ? () => unawaited(_answer()) : null,
      disabledReason: _saving
          ? 'Saving…'
          : _missing
          ? 'Enter every value'
          : 'Enter at least one value',
    ),
    GhostButton(
      label: 'Decline',
      focusNode: _decline,
      onPressed: () => unawaited(_refuse()),
    ),
  ];

  Widget _line(BuildContext context, _Settled settled) {
    final ws = context.ws;
    final (icon, words) = switch (settled) {
      _Settled.saved => (LucideIcons.check, 'Saved securely and kept private'),
      _Settled.declined => (LucideIcons.minus, 'Declined'),
      _Settled.ended => (LucideIcons.minus, 'Request ended'),
    };
    return Semantics(
      liveRegion: true,
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Icon(icon, size: WsMetrics.iconSm, color: ws.textMuted),
          Expanded(
            child: Text(
              '${_secret.label} · $words',
              style: TextStyle(
                color: ws.textMuted,
                fontSize: WsMetrics.fsCompact,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _Input {
  _Input(this.field);

  final BridgeSecretField field;
  final controller = TextEditingController();
  final focus = FocusNode();
  bool shown = false;

  bool get empty => controller.text.trim().isEmpty;

  String get label =>
      field.optional ? '${field.label} (optional)' : field.label;

  void dispose() {
    controller.dispose();
    focus.dispose();
  }
}

class _Link extends StatelessWidget {
  const _Link({required this.state, required this.url});

  final SessionState state;
  final String url;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final host = Uri.tryParse(url)?.host ?? '';
    final opens = canOpenInBrowser(url);
    final content = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(
          host.isEmpty ? url : host,
          style: TextStyle(
            color: ws.text,
            fontSize: WsMetrics.fsUi,
            fontWeight: WsMetrics.fwMedium,
            decoration: opens ? TextDecoration.underline : TextDecoration.none,
          ),
        ),
        if (opens)
          Icon(
            LucideIcons.arrowUpRight,
            size: WsMetrics.iconSm,
            color: ws.text,
          ),
      ],
    );
    return Tooltip(
      message: url,
      child: opens
          ? MouseRegion(
              cursor: SystemMouseCursors.click,
              child: GestureDetector(
                onTap: () => unawaited(openInBrowser(state, url)),
                child: content,
              ),
            )
          : content,
    );
  }
}
