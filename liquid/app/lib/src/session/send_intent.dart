import 'package:flutter/foundation.dart';

class SendIntent extends ChangeNotifier {
  Object? _fresh;
  var _keepHistory = false;
  String? _dismissed;

  Object? get fresh => _fresh;

  bool get keepHistory => _keepHistory;

  String? get dismissedSuggestion => _dismissed;

  void startFresh() {
    _fresh = Object();
    notifyListeners();
  }

  void keepSession([Object? started]) {
    if (_fresh == null || started != null && !identical(started, _fresh)) {
      return;
    }
    _fresh = null;
    notifyListeners();
  }

  set keepHistory(bool keep) {
    if (keep == _keepHistory) return;
    _keepHistory = keep;
    notifyListeners();
  }

  void dismissSuggestion(String run) {
    _dismissed = run;
    notifyListeners();
  }
}
