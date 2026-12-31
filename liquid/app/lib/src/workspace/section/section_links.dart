import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../after_build.dart';
import '../../controls.dart';
import '../../links/thread_link.dart';
import '../../reveal_file.dart' show runOpener;
import '../../rust/api/workspace.dart' show canEmbed;
import '../../rust/third_party/liquid_core.dart' show Embed;
import '../../rust/api/source.dart';
import '../../theme/icons.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../paste.dart' show writeClipboard;

const tableLink = 'liquid://table/';
const pageLink = 'liquid://page/';

({String page, String? block})? liquidReference(String url) {
  if (!url.startsWith(pageLink)) return null;
  final parts = url.substring(pageLink.length).split('/');
  return switch (parts) {
    [final page] when page.isNotEmpty => (page: page, block: null),
    [final page, final block] when page.isNotEmpty && block.isNotEmpty => (
      page: page,
      block: block,
    ),
    _ => null,
  };
}

const codeLink = 'liquid://code/';

String? codeReference(String url) {
  if (!url.startsWith(codeLink)) return null;
  final code = url.substring(codeLink.length);
  return code.isEmpty || code.contains('/') ? null : code;
}

const sourceLink = 'liquid://source/';

const _listKeys = {
  BridgeSourceList.pullRequests: 'pulls',
  BridgeSourceList.issues: 'issues',
  BridgeSourceList.branches: 'branches',
};

typedef OpenSourceTab = void Function(
  String source,
  BridgeSourceList list,
  String tab,
);

({String source, BridgeSourceList list, String tab})? sourceReference(
  String url,
) {
  if (!url.startsWith(sourceLink)) return null;
  final parts = url.substring(sourceLink.length).split('/');
  if (parts.length != 3 || parts.any((part) => part.isEmpty)) return null;
  final list = _listKeys.entries
      .where((entry) => entry.value == parts[1])
      .firstOrNull
      ?.key;
  if (list == null) return null;
  return (source: parts[0], list: list, tab: parts[2]);
}

String sourceLinkOf(String source, BridgeSourceList list, String tab) =>
    '$sourceLink$source/${_listKeys[list]}/$tab';

final _whitespace = RegExp(r'\s');

String? pastedAddress(String text) {
  final trimmed = text.trim();
  if (trimmed.isEmpty || trimmed.contains(_whitespace)) return null;
  final uri = Uri.tryParse(trimmed);
  if (uri == null) return null;
  final web = (uri.scheme == 'http' || uri.scheme == 'https') && uri.host != '';
  final mail = uri.scheme == 'mailto' && uri.path.contains('@');
  return web ||
          mail ||
          trimmed.startsWith(tableLink) ||
          trimmed.startsWith(pageLink) ||
          trimmed.startsWith(sourceLink) ||
          parseThreadLink(trimmed) != null
      ? trimmed
      : null;
}

String? typedAddress(String text) {
  final trimmed = text.trim();
  if (pastedAddress(trimmed) case final address?) return address;
  if (trimmed.contains(_whitespace) || !trimmed.contains('.')) return null;
  return pastedAddress('https://$trimmed');
}

String linkHost(String url) {
  final uri = Uri.tryParse(url);
  if (uri == null) return url;
  if (uri.scheme == 'mailto') return uri.path;
  return uri.host.isEmpty ? url : uri.host;
}

bool get linkModifierHeld {
  final keys = HardwareKeyboard.instance;
  return keys.isMetaPressed ||
      keys.isControlPressed ||
      keys.isShiftPressed ||
      keys.isAltPressed;
}

final _number = RegExp(r'^\+?\d{3,15}$');

abstract final class Links() {
  static bool Function(Uri url)? inApp;

  static void Function(String url)? unopened;

  static bool openedInApp(String url) {
    final uri = Uri.tryParse(url);
    return uri != null &&
        (uri.isScheme('http') || uri.isScheme('https')) &&
        uri.host.isNotEmpty &&
        (inApp?.call(uri) ?? false);
  }

  static Future<void> open(String url) async {
    if (parseThreadLink(url) != null) {
      askedLink.value = url;
      return;
    }
    if (!openedInApp(url)) await browse(url);
  }

  static Future<void> Function(String url) browse = (url) async {
    if (pastedAddress(url) == null ||
        url.startsWith(tableLink) ||
        url.startsWith(pageLink) ||
        url.startsWith(sourceLink) ||
        url.startsWith(threadLink)) {
      return;
    }
    await system('browse', url);
  };

  static Future<void> dial(String number) async {
    if (_number.hasMatch(number)) await system('dial', 'tel:$number');
  }

  static Future<void> Function(String method, String url) system =
      (method, url) async {
        if (Platform.isMacOS) {
          await const MethodChannel('liquid/open')
              .invokeMethod(method, {'url': url});
        } else if (Platform.isLinux) {
          if (await runOpener(('xdg-open', [url])) != null) {
            unopened?.call(url);
          }
        } else if (Platform.isWindows) {
          await Process.run('rundll32', ['url.dll,FileProtocolHandler', url]);
        }
      };
}

typedef LinkChoice = ({String title, String url});

Future<LinkChoice?> pickLink(
  BuildContext context, {
  String? title,
  String url = '',
  bool embed = false,
}) => showDialog<LinkChoice>(
  context: context,
  builder: (_) => _LinkDialog(title: title, url: url, embed: embed),
);

class const _LinkDialog({
  required final String? title,
  required final String url,
  required final bool embed,
}) extends StatefulWidget {
  @override
  State<_LinkDialog> createState() => _LinkDialogState();
}

class _LinkDialogState() extends State<_LinkDialog> with FocusOnOpen {
  late final _title = TextEditingController(text: widget.title);
  late final _address = TextEditingController(text: widget.url);
  @override
  final initialFocus = FocusNode(debugLabel: 'Link address');
  String? _error;

  bool get _adding => widget.url.isEmpty;

  String get _add => widget.embed ? 'Add embed' : 'Add link';

  @override
  void dispose() {
    _title.dispose();
    _address.dispose();
    super.dispose();
  }

  void _save() {
    final url = typedAddress(_address.text);
    if (url == null) {
      setState(() => _error = 'Enter a web address, such as example.com.');
      return;
    }
    final title = _title.text.trim();
    final link = (
      title: title.isEmpty ? (widget.title ?? '') : title,
      url: url,
    );
    if (widget.embed && !canEmbed(embed: embedOf(link))) {
      setState(() => _error = cannotEmbed);
      return;
    }
    Navigator.of(context).pop(link);
  }

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: _adding
        ? _add
        : widget.embed
        ? 'Edit address'
        : 'Edit link',
    actions: [
      PrimaryButton(
        label: _adding ? _add : 'Save',
        shortcut: '⏎',
        onPressed: _save,
      ),
      if (!_adding && !widget.embed)
        SecondaryButton(
          label: 'Remove link',
          onPressed: () =>
              Navigator.of(context).pop((title: widget.title ?? '', url: '')),
        ),
    ],
    children: [
      if (widget.title != null && !_adding) ...[
        TextField(
          key: const Key('link title'),
          controller: _title,
          decoration: const InputDecoration(labelText: 'Title'),
        ),
        const SizedBox(height: WsMetrics.space3),
      ],
      TextField(
        key: const Key('link address'),
        controller: _address,
        focusNode: initialFocus,
        decoration: InputDecoration(
          labelText: 'Address',
          hintText: 'https://',
          errorText: _error,
        ),
        onSubmitted: (_) => _save(),
      ),
      if (widget.embed) ...[
        const SizedBox(height: WsMetrics.space3),
        Text(
          'Everybody who has this Page gets this address. Nobody’s page loads by itself.',
          style: compactStyle(context.ws.textMuted),
        ),
      ],
    ],
  );
}

Embed embedOf(LinkChoice link) => Embed(
  name: link.title.isEmpty ? linkHost(link.url) : link.title,
  address: link.url,
);

const cannotEmbed =
    'An embed takes a web address without a user name. The address and the name '
    'hold at most 2,000 characters each.';

bool isWebAddress(String url) =>
    url.startsWith('https://') || url.startsWith('http://');

class const AddressText(final String url, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final host = isWebAddress(url) ? Uri.tryParse(url)?.host ?? '' : '';
    final at = host.isEmpty ? 0 : url.indexOf(host);
    return Text.rich(
      TextSpan(
        style: compactStyle(ws.textMuted),
        children: at <= 0
            ? [TextSpan(text: url)]
            : [
                TextSpan(text: url.substring(0, at)),
                TextSpan(
                  text: host,
                  style: compactStyle(ws.text, WsMetrics.fwSemibold),
                ),
                TextSpan(text: url.substring(at + host.length)),
              ],
      ),
      textDirection: .ltr,
    );
  }
}

class const LinkCard({
  super.key,
  required final String url,
  required final VoidCallback onEdit,
  required final VoidCallback? onOpenHere,
  required final VoidCallback onEnter,
  required final VoidCallback onExit,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return MouseRegion(
      onEnter: (_) => onEnter(),
      onExit: (_) => onExit(),
      child: FloatingPanel(
        padding: const .symmetric(
          horizontal: WsMetrics.space2,
          vertical: WsMetrics.space1,
        ),
        child: Row(
          mainAxisSize: .min,
          children: [
            Icon(
              url.startsWith(pageLink)
                  ? LucideIcons.fileText
                  : LucideIcons.link,
              size: 14,
              color: ws.textMuted,
            ),
            const SizedBox(width: WsMetrics.space2),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 420),
              child: AddressText(url),
            ),
            const SizedBox(width: WsMetrics.space2),
            if (onOpenHere case final open?)
              GhostButton(label: 'Open here', onPressed: open),
            GhostButton(label: 'Edit', onPressed: onEdit),
            LiquidIconButton(
              icon: LucideIcons.copy,
              tooltip: 'Copy link',
              onPressed: () => writeClipboard(url),
            ),
          ],
        ),
      ),
    );
  }
}
