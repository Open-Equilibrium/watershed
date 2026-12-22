import 'dart:async';

import 'package:flutter/material.dart';
import 'package:webview_flutter/webview_flutter.dart';

import '../browser/end_page.dart';
import 'sealed_navigation.dart';

const sealedPageFailure = 'LiquidPageFailure';

class SealedPage extends StatefulWidget {
  const SealedPage({
    super.key,
    required this.document,
    required this.label,
    required this.onFailure,
  });

  final String document;
  final String label;
  final VoidCallback onFailure;

  static Widget Function(String document, String label, VoidCallback onFailure)
  view = (document, label, onFailure) =>
      SealedPage(document: document, label: label, onFailure: onFailure);

  @override
  State<SealedPage> createState() => _SealedPageState();
}

class _SealedPageState extends State<SealedPage> {
  var _loaded = false;
  late final _controller = openPage()
    ..setJavaScriptMode(JavaScriptMode.unrestricted)
    ..addJavaScriptChannel(
      sealedPageFailure,
      onMessageReceived: (_) {
        if (mounted) widget.onFailure();
      },
    )
    ..setNavigationDelegate(
      NavigationDelegate(
        onNavigationRequest: (request) =>
            sealedNavigation(request.url, loaded: _loaded),
        onPageFinished: (_) => _loaded = true,
      ),
    );

  void _load(String document) {
    _loaded = false;
    unawaited(_controller.loadHtmlString(document));
  }

  @override
  void initState() {
    super.initState();
    _load(widget.document);
  }

  @override
  void didUpdateWidget(SealedPage old) {
    super.didUpdateWidget(old);
    if (old.document != widget.document) _load(widget.document);
  }

  @override
  void dispose() {
    unawaited(endPage(_controller));
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Semantics(
    label: widget.label,
    child: WebViewWidget(controller: _controller),
  );
}
