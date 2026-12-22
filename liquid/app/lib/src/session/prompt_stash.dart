import 'package:flutter/foundation.dart';

typedef StashedFile = ({String name, bool image, Uint8List bytes});

class StashedPrompt {
  const StashedPrompt({
    required this.stashedMs,
    required this.prompt,
    this.files = const [],
  });

  final int stashedMs;
  final String prompt;
  final List<StashedFile> files;
}

class PromptStash extends ValueNotifier<List<StashedPrompt>> {
  PromptStash() : super(const []);

  static const most = 100;

  bool get full => value.length >= most;

  void add(StashedPrompt entry) => value = [entry, ...value];

  void remove(StashedPrompt entry) => value = [
    for (final kept in value)
      if (!identical(kept, entry)) kept,
  ];
}
