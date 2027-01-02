import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/paste.dart';

void pageClipboard(void Function(Pasted) save) {
  final prior = readClipboard;
  addTearDown(() => readClipboard = prior);
  var board = const Pasted();
  readClipboard = () async => board;
  TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
      .setMockMethodCallHandler(const MethodChannel('liquid/clipboard'), (
        call,
      ) async {
        final data = (call.arguments as Map).cast<String, Object?>();
        board = pastedFrom({...data, 'change': (board.change ?? 0) + 1});
        save(board);
        return null;
      });
}
