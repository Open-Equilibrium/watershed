import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:webview_flutter/webview_flutter.dart';

import '../browser/end_page.dart';
import 'sealed_navigation.dart';

const _policy =
    "default-src 'none'; script-src 'unsafe-inline'; "
    "style-src 'unsafe-inline'; img-src data: blob:; font-src data:; "
    "worker-src 'none'; form-action 'none'; base-uri 'none'";

String artifactDocument(String page) =>
    '<!doctype html><meta charset="utf-8">'
    '<meta http-equiv="Content-Security-Policy" content="$_policy">'
    '<meta name="color-scheme" content="light dark"><body style="margin:0">'
    '<iframe sandbox="allow-scripts" referrerpolicy="no-referrer" '
    'srcdoc="${const HtmlEscape(HtmlEscapeMode.attribute).convert(page)}" '
    'style="display:block;width:100%;height:100vh;border:0;background:white">'
    '</iframe>';

NavigationDecision artifactNavigation(
  NavigationRequest request, {
  required bool loaded,
}) => !loaded && !request.isMainFrame && request.url == 'about:srcdoc'
    ? NavigationDecision.navigate
    : sealedNavigation(request.url, loaded: loaded);

Widget webKitArtifactView(String page, String name) =>
    _ArtifactView(page: page, name: name);

class _ArtifactView extends StatefulWidget {
  const _ArtifactView({required this.page, required this.name});

  final String page;
  final String name;

  @override
  State<_ArtifactView> createState() => _ArtifactViewState();
}

class _ArtifactViewState extends State<_ArtifactView> {
  var _loaded = false;
  final _controller = openPage();

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    await _controller.setJavaScriptMode(JavaScriptMode.unrestricted);
    await _controller.setNavigationDelegate(
      NavigationDelegate(
        onNavigationRequest: (request) =>
            artifactNavigation(request, loaded: _loaded),
        onPageFinished: (_) => _loaded = true,
      ),
    );
    await _controller.loadHtmlString(artifactDocument(widget.page));
  }

  @override
  void dispose() {
    unawaited(endPage(_controller));
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Semantics(
    label: widget.name,
    child: WebViewWidget(controller: _controller),
  );
}
