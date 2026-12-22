import 'package:webview_flutter/webview_flutter.dart';

final _link = RegExp(r'^about:blank#link-(\d{1,9})$');

int? followedLink(String url) {
  final link = _link.firstMatch(url);
  return link == null ? null : int.parse(link[1]!);
}

NavigationDecision sealedNavigation(
  String url, {
  required bool loaded,
  bool inner = false,
}) => (!loaded && url == 'about:blank') || (inner && url == 'about:srcdoc')
    ? NavigationDecision.navigate
    : NavigationDecision.prevent;
