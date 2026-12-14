import 'dart:async';

import 'package:flutter/material.dart';
import 'package:webview_flutter/webview_flutter.dart';

const _minHeight = 80.0;
const _maxHeight = 20000.0;

Widget webKitNotebookHtmlView(String document, String label) =>
    _NotebookHtmlView(document: document, label: label);

class _NotebookHtmlView extends StatefulWidget {
  const _NotebookHtmlView({required this.document, required this.label});

  final String document;
  final String label;

  @override
  State<_NotebookHtmlView> createState() => _NotebookHtmlViewState();
}

class _NotebookHtmlViewState extends State<_NotebookHtmlView> {
  var _loaded = false;
  var _height = _minHeight;
  final _controller = WebViewController();

  Future<void> _load() async {
    _loaded = false;
    await _controller.setJavaScriptMode(JavaScriptMode.disabled);
    await _controller.loadHtmlString(widget.document);
  }

  @override
  void initState() {
    super.initState();
    unawaited(_controller.setBackgroundColor(Colors.transparent));
    unawaited(
      _controller.setNavigationDelegate(
        NavigationDelegate(
          onNavigationRequest: (request) =>
              !_loaded && request.url == 'about:blank'
              ? NavigationDecision.navigate
              : NavigationDecision.prevent,
          onPageFinished: (_) {
            _loaded = true;
            unawaited(_measure());
          },
        ),
      ),
    );
    unawaited(_load());
  }

  @override
  void didUpdateWidget(_NotebookHtmlView old) {
    super.didUpdateWidget(old);
    if (old.document != widget.document) unawaited(_load());
  }

  Future<void> _measure() async {
    try {
      final height = await _controller.runJavaScriptReturningResult(
        'document.documentElement.scrollHeight',
      );
      final value = double.tryParse('$height');
      if (!mounted || value == null || !value.isFinite || value <= 0) return;
      setState(() => _height = value.clamp(_minHeight, _maxHeight));
    } on Object {
      return;
    }
  }

  @override
  Widget build(BuildContext context) => Semantics(
    label: widget.label,
    child: SizedBox(
      height: _height,
      child: WebViewWidget(controller: _controller),
    ),
  );
}
