import 'dart:async';

import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_markdown.dart';

Future<void> testExecutable(FutureOr<void> Function() testMain) async {
  ChatMarkdown.grow = WholeMarkdown.new;
  await testMain();
}
