import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'agent/session_menus.dart' show systemOpen;
import 'controls.dart';
import 'copied.dart';
import 'link_address.dart';
import 'theme/tokens.g.dart';

const unsafeSignInLink =
    'This sign-in link is not a web address, so it was not opened.';
const _notOpened =
    'Could not open the sign-in page. Copy the link and open it in your '
    'browser.';
const _pastedLength = 16384;
const _neverSecrets = 'Never paste a password or a key.';

Future<String?> openSignInPage(String url) async {
  if (Uri.tryParse(url)?.isScheme('https') != true) return unsafeSignInLink;
  return await openedInBrowser(url) ? null : _notOpened;
}

Future<bool> openedInBrowser(String url) async {
  try {
    return (await systemOpen(url)).exitCode == 0;
  } on ProcessException catch (_) {
    return false;
  }
}

class SignInPage extends StatelessWidget {
  const SignInPage({
    super.key,
    required this.url,
    required this.open,
    required this.onOpen,
    required this.copy,
    required this.onError,
    this.disabledReason,
  });

  final String url;
  final String open;
  final VoidCallback? onOpen;
  final Future<void> Function() copy;
  final ValueChanged<String> onError;
  final String? disabledReason;

  @override
  Widget build(BuildContext context) => Row(
    spacing: WsMetrics.space2,
    children: [
      Flexible(
        child: LinkAddress(url: url, onOpen: onOpen),
      ),
      CopyButton(label: 'Copy sign-in link', copy: copy, onError: onError),
      const SizedBox(width: WsMetrics.space2),
      SecondaryButton(
        focusable: true,
        label: open,
        onPressed: onOpen,
        disabledReason: disabledReason,
      ),
    ],
  );
}

class PastedBackField extends StatelessWidget {
  const PastedBackField({
    super.key,
    required this.label,
    required this.controller,
    this.code = false,
    this.enabled = true,
    this.onSubmitted,
  });

  final String label;
  final TextEditingController controller;
  final bool code;
  final bool enabled;
  final VoidCallback? onSubmitted;

  @override
  Widget build(BuildContext context) => TextField(
    controller: controller,
    enabled: enabled,
    obscureText: code,
    autocorrect: false,
    enableSuggestions: false,
    keyboardType: code ? null : TextInputType.url,
    inputFormatters: [LengthLimitingTextInputFormatter(_pastedLength)],
    onSubmitted: (_) => onSubmitted?.call(),
    decoration: InputDecoration(
      labelText: label,
      helperText: _neverSecrets,
      isDense: true,
    ),
  );
}
