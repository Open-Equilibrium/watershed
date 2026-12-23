import 'package:flutter/foundation.dart';

import '../rust/api/session.dart' show BridgeThreadReference;

class SendIntent() extends ChangeNotifier {
  final threads = ValueNotifier<List<BridgeThreadReference>>(const []);
  var _fresh = false;
  var _keepHistory = false;
  String? _dismissed;

  bool get fresh => _fresh;

  bool get keepHistory => _keepHistory;

  String? get dismissedSuggestion => _dismissed;

  void startFresh() {
    if (_fresh) return;
    _fresh = true;
    notifyListeners();
  }

  void keepSession() {
    if (!_fresh) return;
    _fresh = false;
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
