import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_address.dart';
import '../browser/browser_engine.dart';
import '../controls.dart';
import '../session/backend.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _noSession =
    "A localhost address runs on another agent host, which can't open without its thread.";

void _closeOn(SessionBackend relay) =>
    unawaited(relay.previewClose().catchError((Object _) {}));

class BrowserTab extends StatefulWidget {
  const BrowserTab({
    super.key,
    required this.page,
    required this.remote,
    this.relay,
    required this.onError,
    required this.onOpenInBrowser,
  });

  final BrowserPage page;
  final bool remote;
  final SessionBackend? relay;
  final ValueChanged<String> onError;
  final ValueChanged<Uri> onOpenInBrowser;

  @override
  State<BrowserTab> createState() => _BrowserTabState();
}

class _BrowserTabState extends State<BrowserTab> {
  final _address = TextEditingController();
  final _focus = FocusNode(debugLabel: 'browser address');

  BrowserStatus get _status => widget.page.status;

  @override
  void initState() {
    super.initState();
    widget.page.addListener(_pageChanged);
  }

  @override
  void didUpdateWidget(BrowserTab old) {
    super.didUpdateWidget(old);
    if (!identical(old.page, widget.page)) {
      old.page.removeListener(_pageChanged);
      widget.page.addListener(_pageChanged);
    }
    if (!identical(old.relay, widget.relay)) _closeRelay();
  }

  @override
  void dispose() {
    widget.page.removeListener(_pageChanged);
    _closeRelay();
    _address.dispose();
    _focus.dispose();
    super.dispose();
  }

  SessionBackend? _relayed;

  void _closeRelay() {
    final relay = _relayed;
    _relayed = null;
    if (relay != null) _closeOn(relay);
  }

  Future<void> _openRelay(SessionBackend relay, Uri address) async {
    try {
      await relay.previewOpen(address.port);
    } catch (error) {
      widget.onError('Could not open $address: $error');
      return;
    }
    if (!mounted) return _closeOn(relay);
    _relayed = relay;
    await widget.page.load(address);
  }

  void _pageChanged() {
    if (!_focus.hasFocus) _showPageAddress();
    setState(() {});
  }

  void _showPageAddress() {
    writeText(_address, TextEditingValue(text: _status.url?.toString() ?? ''));
  }

  void _submit(String text) {
    final Uri? address;
    try {
      address = browserAddressOf(text);
    } on FormatException catch (error) {
      widget.onError(error.message);
      return;
    }
    if (address == null) return;
    _focus.unfocus();
    if (widget.remote && browserIsLoopback(address)) {
      final relay = widget.relay;
      if (relay == null) {
        widget.onError(_noSession);
        return;
      }
      unawaited(_openRelay(relay, address));
      return;
    }
    unawaited(widget.page.load(address));
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent ||
        event.logicalKey != LogicalKeyboardKey.escape) {
      return KeyEventResult.ignored;
    }
    _showPageAddress();
    _focus.unfocus();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final url = _status.url;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          height: 38,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
          decoration: BoxDecoration(
            border: Border(bottom: BorderSide(color: ws.border)),
          ),
          child: Row(
            children: [
              LiquidIconButton(
                key: const Key('browser back'),
                icon: LucideIcons.arrowLeft,
                tooltip: 'Back',
                disabledReason: 'No earlier page in this tab.',
                onPressed: _status.canGoBack ? widget.page.back : null,
              ),
              LiquidIconButton(
                key: const Key('browser forward'),
                icon: LucideIcons.arrowRight,
                tooltip: 'Forward',
                disabledReason: 'No later page in this tab.',
                onPressed: _status.canGoForward ? widget.page.forward : null,
              ),
              LiquidIconButton(
                key: const Key('browser refresh'),
                icon: LucideIcons.refreshCw,
                tooltip: 'Refresh',
                disabledReason: 'Open a page first.',
                onPressed: url == null ? null : widget.page.reload,
              ),
              Expanded(
                child: Focus(
                  onKeyEvent: _key,
                  child: TextField(
                    key: const Key('browser address'),
                    controller: _address,
                    focusNode: _focus,
                    textInputAction: TextInputAction.go,
                    onSubmitted: _submit,
                    decoration: const InputDecoration.collapsed(
                      hintText: 'Search or enter URL',
                    ),
                    style: TextStyle(color: ws.text),
                  ),
                ),
              ),
              LiquidIconButton(
                key: const Key('browser open'),
                icon: LucideIcons.externalLink,
                tooltip: 'Open in system browser',
                disabledReason: 'Open a page first.',
                onPressed: url == null
                    ? null
                    : () => widget.onOpenInBrowser(url),
              ),
            ],
          ),
        ),
        Expanded(child: url == null ? const _Empty() : widget.page.view),
      ],
    );
  }
}

class _Empty extends StatelessWidget {
  const _Empty();

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(WsMetrics.space4),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              'No preview yet',
              style: TextStyle(color: ws.text, fontWeight: WsMetrics.fwMedium),
            ),
            Text(
              'Type a URL above, or run a dev script.',
              textAlign: TextAlign.center,
              style: TextStyle(color: ws.textMuted),
            ),
          ],
        ),
      ),
    );
  }
}
