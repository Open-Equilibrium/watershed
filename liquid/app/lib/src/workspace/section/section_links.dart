import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../controls.dart';
import '../../theme/icons.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../focus_gate.dart';
import '../paste.dart' show writeClipboard;

typedef LinkRun = ({int para, int start, int end, String url});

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

final _whitespace = RegExp(r'\s');

String? pastedAddress(String text) {
  final trimmed = text.trim();
  if (trimmed.isEmpty || trimmed.contains(_whitespace)) return null;
  final uri = Uri.tryParse(trimmed);
  if (uri == null) return null;
  final web = (uri.scheme == 'http' || uri.scheme == 'https') && uri.host != '';
  final mail = uri.scheme == 'mailto' && uri.path.contains('@');
  return web || mail || trimmed.startsWith(pageLink) ? trimmed : null;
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

abstract final class Links {
  static Future<void> Function(String url) browse = (url) async {
    if (pastedAddress(url) == null || url.startsWith(pageLink)) return;
    if (Platform.isMacOS) {
      await const MethodChannel('liquid/open')
          .invokeMethod('browse', {'url': url});
    } else if (Platform.isLinux) {
      await Process.run('xdg-open', [url]);
    } else if (Platform.isWindows) {
      await Process.run('rundll32', ['url.dll,FileProtocolHandler', url]);
    }
  };
}

typedef LinkChoice = ({String title, String url, Object? request});

Future<LinkChoice?> showLinkDialog(
  BuildContext context, {
  String? title,
  String url = '',
  Object? request,
  Object Function()? beginRequest,
}) => showDialog<LinkChoice>(
  context: context,
  builder: (_) => _LinkDialog(
    title: title,
    url: url,
    request: request,
    beginRequest: beginRequest,
  ),
);

class _LinkDialog extends StatefulWidget {
  const _LinkDialog({
    required this.title,
    required this.url,
    this.request,
    this.beginRequest,
  });

  final String? title;
  final String url;
  final Object? request;
  final Object Function()? beginRequest;

  @override
  State<_LinkDialog> createState() => _LinkDialogState();
}

class _LinkDialogState extends State<_LinkDialog> {
  late final _title = TextEditingController(text: widget.title);
  late final _address = TextEditingController(text: widget.url);
  final _addressFocus = FocusNode(debugLabel: 'Link address');
  String? _error;

  bool get _adding => widget.url.isEmpty;

  @override
  void initState() {
    super.initState();
    final request = widget.request;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) focusAfterWait(request, _addressFocus);
    });
  }

  @override
  void dispose() {
    _title.dispose();
    _address.dispose();
    _addressFocus.dispose();
    super.dispose();
  }

  void _save() {
    final url = typedAddress(_address.text);
    if (url == null) {
      setState(() => _error = 'Enter a web address, such as example.com.');
      return;
    }
    final title = _title.text.trim();
    Navigator.of(context).pop((
      title: title.isEmpty ? (widget.title ?? '') : title,
      url: url,
      request: widget.beginRequest?.call(),
    ));
  }

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: _adding ? 'Add link' : 'Edit link',
    actions: [
      PrimaryButton(
        label: _adding ? 'Add link' : 'Save',
        shortcut: '⏎',
        onPressed: _save,
      ),
      if (!_adding)
        SecondaryButton(
          label: 'Remove link',
          onPressed: () => Navigator.of(context).pop((
            title: widget.title ?? '',
            url: '',
            request: widget.beginRequest?.call(),
          )),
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
        focusNode: _addressFocus,
        decoration: InputDecoration(
          labelText: 'Address',
          hintText: 'https://',
          errorText: _error,
        ),
        onSubmitted: (_) => _save(),
      ),
    ],
  );
}

class LinkCard extends StatelessWidget {
  const LinkCard({
    super.key,
    required this.url,
    required this.onEdit,
    required this.onEnter,
    required this.onExit,
  });

  final String url;
  final VoidCallback onEdit;
  final VoidCallback onEnter;
  final VoidCallback onExit;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return MouseRegion(
      onEnter: (_) => onEnter(),
      onExit: (_) => onExit(),
      child: FloatingPanel(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space2,
          vertical: WsMetrics.space1,
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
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
              constraints: const BoxConstraints(maxWidth: 280),
              child: Text(
                url,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  color: ws.textMuted,
                  fontSize: WsMetrics.fsCompact,
                ),
              ),
            ),
            const SizedBox(width: WsMetrics.space2),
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
