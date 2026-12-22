import 'dart:collection';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

class MacInput {
  MacInput(this.tester);

  final WidgetTester tester;
  final _coming = Queue<Map<dynamic, dynamic>>();
  var _read = 0;
  var _client = -1;

  String text = '';
  int _base = 0;
  int _extent = 0;
  TextRange _marked = TextRange.empty;

  bool get waiting {
    _collect();
    return _coming.isNotEmpty;
  }

  bool get composing => _marked.isValid;
  TextRange get marked => _marked;
  TextSelection get selection =>
      TextSelection(baseOffset: _base, extentOffset: _extent);
  int get start => _base < _extent ? _base : _extent;
  int get end => _base < _extent ? _extent : _base;

  void _collect() {
    final log = tester.testTextInput.log;
    if (_read > log.length) _read = 0;
    for (; _read < log.length; _read++) {
      final MethodCall(:method, :arguments) = log[_read];
      if (method == 'TextInput.setClient') {
        _coming.clear();
        _client = (arguments as List<dynamic>).first as int;
      }
      if (method == 'TextInput.setEditingState') {
        _coming.add(arguments as Map<dynamic, dynamic>);
      }
    }
  }

  void hear([int? most]) {
    _collect();
    for (var i = 0; _coming.isNotEmpty && (most == null || i < most); i++) {
      final state = _coming.removeFirst();
      final value = TextEditingValue.fromJSON(state.cast());
      text = value.text.split('\x00').first;
      if (text.startsWith('\uFEFF')) text = text.substring(1);
      _base = value.selection.isValid ? value.selection.baseOffset : 0;
      _extent = value.selection.isValid ? value.selection.extentOffset : 0;
      _marked = value.composing.isCollapsed ? TextRange.empty : value.composing;
    }
  }

  Future<void> _say(String old, int from, int to, String typed) {
    final codec = SystemChannels.textInput.codec;
    final deltas =
        tester.testTextInput.setClientArgs?['enableDeltaModel'] == true;
    if (!deltas) {
      tester.testTextInput.updateEditingValue(
        TextEditingValue(text: text, selection: selection, composing: _marked),
      );
      return Future.value();
    }
    return tester.binding.defaultBinaryMessenger.handlePlatformMessage(
      SystemChannels.textInput.name,
      codec.encodeMethodCall(
        MethodCall('TextInputClient.updateEditingStateWithDeltas', [
          _client,
          {
            'deltas': [
              {
                'oldText': old,
                'deltaText': typed,
                'deltaStart': from,
                'deltaEnd': to,
                'selectionBase': _base,
                'selectionExtent': _extent,
                'selectionAffinity': 'TextAffinity.downstream',
                'selectionIsDirectional': false,
                'composingBase': _marked.start,
                'composingExtent': _marked.end,
              },
            ],
          },
        ]),
      ),
      (_) {},
    );
  }

  Future<void> type(String typed, {TextRange? over}) {
    if (over != null && !composing) {
      _base = over.start;
      _extent = over.end;
    }
    final old = text;
    final range = composing ? _marked : TextRange(start: start, end: end);
    text = text.replaceRange(range.start, range.end, typed);
    _base = _extent = range.start + typed.length;
    _marked = TextRange.empty;
    return _say(old, range.start, range.end, typed);
  }

  Future<void> compose(
    String composed, {
    TextSelection? clause,
    TextRange? over,
  }) {
    final old = text;
    final chosen = TextRange(start: start, end: end);
    if (!composing) _marked = TextRange.collapsed(start);
    if (over != null) {
      _marked = over;
      _base = _extent = over.start;
    }
    final before = _marked;
    final reported = over == null && !chosen.isCollapsed ? chosen : before;
    if (composed.isNotEmpty || !before.isCollapsed) {
      final range = before.isCollapsed
          ? TextRange(start: start, end: end)
          : before;
      text = text.replaceRange(range.start, range.end, composed);
      _marked = TextRange(
        start: before.start,
        end: before.start + composed.length,
      );
      final inside = clause ?? TextSelection.collapsed(offset: composed.length);
      _base = before.start + inside.baseOffset;
      _extent = before.start + inside.extentOffset;
    }
    return _say(old, reported.start, reported.end, composed);
  }

  Future<void> confirm() {
    if (composing && !_marked.isCollapsed) _base = _extent = _marked.end;
    _marked = TextRange.empty;
    return _say(text, -1, -1, '');
  }
}
