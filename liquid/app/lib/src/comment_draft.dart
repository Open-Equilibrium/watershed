import 'package:flutter/foundation.dart';

class CommentDraft(var String _text) extends ChangeNotifier {
  String get text => _text;
  int _revision = 0;
  int get revision => _revision;

  void write(String text) {
    if (text == _text) return;
    _text = text;
    _revision++;
    notifyListeners();
  }
}
