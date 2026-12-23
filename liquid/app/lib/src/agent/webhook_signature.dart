import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/scheduled_tasks.dart';
import '../rust/api/session.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'dialog_field.dart';
import 'secret_box.dart';

class WebhookSignatureDraft extends ChangeNotifier {
  WebhookSignatureDraft(this._saved);

  final BridgeWebhookSignature? _saved;
  late var _on = _saved != null;
  late var _encoding = _saved?.encoding ?? 'hex';
  late final _header = TextEditingController(
    text: _saved?.header ?? 'x-hub-signature-256',
  );
  late final _prefix = TextEditingController(text: _saved?.prefix ?? 'sha256=');
  final _secret = SecretInput();

  BridgeWebhookSignature get _check => BridgeWebhookSignature(
    header: _header.text.trim(),
    encoding: _encoding,
    prefix: _prefix.text,
  );

  bool get ends => _saved != null && !_on;

  bool get changed => ends || _on && (_check != _saved || !_secret.empty);

  String? get problem =>
      _on && (_check.header.isEmpty || _saved == null && _secret.empty)
      ? 'Enter the signature header and secret.'
      : null;

  BridgeSignatureEdit get edit => BridgeSignatureEdit(
    check: _on ? _check : null,
    secret: _on && !_secret.empty
        ? BridgeSecretValue(field: 'signature', value: _secret.controller.text)
        : null,
  );

  void forget() => _secret.forget();

  void _require(bool on) {
    _on = on;
    if (!on) forget();
    notifyListeners();
  }

  void _encode(String encoding) {
    _encoding = encoding;
    notifyListeners();
  }

  @override
  void dispose() {
    _header.dispose();
    _prefix.dispose();
    _secret.dispose();
    super.dispose();
  }
}

class WebhookSignatureFields extends StatelessWidget {
  const WebhookSignatureFields(this.draft, {super.key});

  final WebhookSignatureDraft draft;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: draft,
    builder: (context, _) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space4,
      children: [
        DialogField(
          'Signature',
          notes: const [
            'Reject requests without a valid HMAC-SHA256 signature of the '
                'body.',
          ],
          child: Row(
            children: [
              Expanded(
                child: ExcludeSemantics(
                  child: Text(
                    'Require signature',
                    style: uiStyle(context.ws.text),
                  ),
                ),
              ),
              Semantics(
                label: 'Require signature',
                child: Switch(
                  key: const Key('signature-required'),
                  value: draft._on,
                  onChanged: draft._require,
                ),
              ),
            ],
          ),
        ),
        if (draft._on) ..._fields(),
      ],
    ),
  );

  List<Widget> _fields() => [
    DialogField(
      'Header',
      child: TextField(
        key: const Key('signature-header'),
        controller: draft._header,
        decoration: const InputDecoration(isDense: true),
      ),
    ),
    DialogField(
      'Prefix',
      child: TextField(
        key: const Key('signature-prefix'),
        controller: draft._prefix,
        decoration: const InputDecoration(isDense: true, hintText: 'None'),
      ),
    ),
    DialogField(
      'Encoding',
      child: Segments<String>(
        options: const [('hex', 'hex'), ('base64', 'base64')],
        selected: draft._encoding,
        dense: true,
        onSelect: draft._encode,
      ),
    ),
    DialogField(
      'Secret',
      notes: [
        if (draft._saved != null)
          'A signing secret is set. Enter a new one to replace it.',
      ],
      child: SecretBox(
        draft._secret,
        key: const Key('signature-secret'),
        label: 'Signing secret',
        hint: draft._saved == null ? 'Shared secret' : 'Unchanged',
      ),
    ),
  ];
}
