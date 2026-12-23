import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'controls.dart';
import 'copied.dart';
import 'link_address.dart';
import 'system_open.dart';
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

class const SignInPage({
  super.key,
  required final String url,
  required final String open,
  required final VoidCallback? onOpen,
  required final Future<void> Function() copy,
  required final ValueChanged<String> onError,
  final String? disabledReason,
}) extends StatelessWidget {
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

class const PastedBackField({
  super.key,
  required final String label,
  required final TextEditingController controller,
  final bool code = false,
  final bool enabled = true,
  final VoidCallback? onSubmitted,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => TextField(
    controller: controller,
    enabled: enabled,
    obscureText: code,
    autocorrect: false,
    enableSuggestions: false,
    keyboardType: code ? null : .url,
    inputFormatters: [LengthLimitingTextInputFormatter(_pastedLength)],
    onSubmitted: (_) => onSubmitted?.call(),
    decoration: InputDecoration(
      labelText: label,
      helperText: _neverSecrets,
      isDense: true,
    ),
  );
}
