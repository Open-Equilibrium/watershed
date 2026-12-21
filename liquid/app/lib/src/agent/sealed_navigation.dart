import 'package:webview_flutter/webview_flutter.dart';

NavigationDecision sealedNavigation(String url, {required bool loaded}) =>
    !loaded && url == 'about:blank'
    ? NavigationDecision.navigate
    : NavigationDecision.prevent;
