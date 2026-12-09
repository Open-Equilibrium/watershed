import 'package:flutter/foundation.dart';

const browserHistoryMax = 50;
const browserRecentShown = 8;

typedef BrowserVisit = ({Uri url, String? title, DateTime at});

class BrowserHistory extends ChangeNotifier {
  final _visits = <BrowserVisit>[];

  int get length => _visits.length;

  List<BrowserVisit> get recent =>
      List.unmodifiable(_visits.take(browserRecentShown));

  void visit(Uri url, String? title, DateTime at) {
    final top = _visits.firstOrNull;
    if (top != null &&
        top.url == url &&
        (title == null || top.title == title)) {
      return;
    }
    final known = _visits.where((visit) => visit.url == url).firstOrNull;
    _visits
      ..removeWhere((visit) => visit.url == url)
      ..insert(0, (url: url, title: title ?? known?.title, at: at));
    if (_visits.length > browserHistoryMax) _visits.removeLast();
    notifyListeners();
  }

  void remove(Uri url) {
    final before = _visits.length;
    _visits.removeWhere((visit) => visit.url == url);
    if (_visits.length != before) notifyListeners();
  }
}
