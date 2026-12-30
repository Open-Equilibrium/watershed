import 'dart:async';
import 'dart:collection';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

typedef _State = ({TextEditingValue value, Completer<void> heard});

final _systems = Expando<MacInput>();

MacInput macOf(WidgetTester tester) => _systems[tester] ??= MacInput(tester);

class MacInput(final WidgetTester tester) {
  this {
    tester.testTextInput.log.forEach(_take);
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.allMessagesHandler = (channel, handler, message) {
      if (handler == null) return messenger.delegate.send(channel, message);
      final answer = handler(message);
      if (channel != SystemChannels.textInput.name) return answer;
      final heard = _take(
        SystemChannels.textInput.codec.decodeMethodCall(message),
      );
      return heard == null ? answer : heard.then((_) => answer);
    };
    addTearDown(() => messenger.allMessagesHandler = null);
  }

  final _coming = Queue<_State>();
  var _client = -1;

  String text = '';
  int repeated = 0;
  int _base = 0;
  int _extent = 0;
  TextRange _marked = .empty;

  int get coming => _coming.length;
  bool get waiting => _coming.isNotEmpty;
  bool get composing => _marked.isValid;
  TextRange get marked => _marked;
  TextSelection get selection =>
      TextSelection(baseOffset: _base, extentOffset: _extent);
  int get start => _base < _extent ? _base : _extent;
  int get end => _base < _extent ? _extent : _base;

  Future<void>? _take(MethodCall call) {
    final MethodCall(:method, :arguments) = call;
    if (method == 'TextInput.setClient') {
      _client = (arguments as List<dynamic>).first as int;
      while (waiting) {
        _coming.removeFirst().heard.complete();
      }
    }
    if (method != 'TextInput.setEditingState') return null;
    final heard = Completer<void>();
    final value = TextEditingValue.fromJSON((arguments as Map).cast());
    _coming.add((value: value, heard: heard));
    return heard.future;
  }

  void hear([int? most]) {
    for (var i = 0; waiting && (most == null || i < most); i++) {
      final before = (text, selection, _marked);
      final (:value, :heard) = _coming.removeFirst();
      text = value.text.split('\x00').first;
      if (text.startsWith('\uFEFF')) text = text.substring(1);
      _base = value.selection.isValid ? value.selection.baseOffset : 0;
      _extent = value.selection.isValid ? value.selection.extentOffset : 0;
      _marked = value.composing.isCollapsed ? .empty : value.composing;
      if (before == (text, selection, _marked)) repeated++;
      heard.complete();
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

  Future<void> type(
    String typed, {
    TextRange? over,
    bool plainInsertion = false,
  }) {
    if (over != null && !composing) {
      _base = over.start;
      _extent = over.end;
    }
    final old = text;
    final range = composing ? _marked : TextRange(start: start, end: end);
    text = text.replaceRange(range.start, range.end, typed);
    _base = _extent = range.start + typed.length;
    _marked = .empty;
    return _say(
      old,
      range.start,
      plainInsertion ? range.start : range.end,
      typed,
    );
  }

  Future<void> compose(
    String composed, {
    TextSelection? clause,
    TextRange? over,
    bool plainInsertion = false,
  }) {
    final old = text;
    final chosen = TextRange(start: start, end: end);
    if (!composing) _marked = .collapsed(start);
    if (over != null) {
      _marked = over;
      _base = _extent = over.start;
    }
    final before = _marked;
    final reported = over == null && !chosen.isCollapsed && !plainInsertion
        ? chosen
        : before;
    if (composed.isNotEmpty || !before.isCollapsed) {
      final range = before.isCollapsed
          ? TextRange(start: start, end: end)
          : before;
      text = text.replaceRange(range.start, range.end, composed);
      _marked = TextRange(
        start: before.start,
        end: before.start + composed.length,
      );
      final inside = clause ?? .collapsed(offset: composed.length);
      _base = before.start + inside.baseOffset;
      _extent = before.start + inside.extentOffset;
    }
    return _say(old, reported.start, reported.end, composed);
  }

  Future<void> caret(int at) {
    _base = _extent = at;
    return _say(text, -1, -1, '');
  }

  Future<void> confirm() {
    if (composing && !_marked.isCollapsed) _base = _extent = _marked.end;
    _marked = .empty;
    return _say(text, -1, -1, '');
  }
}
