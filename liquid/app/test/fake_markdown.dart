import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

class WholeMarkdown() extends Fake implements BridgeGrowingMarkdown {
  var _text = '';
  var _shown = 0;

  @override
  List<BridgeMarkdownPatch> add({required String piece}) {
    _text += piece;
    final blocks = ChatMarkdown.read(_text);
    final removed = _shown;
    _shown = blocks.length;
    return [BridgeMarkdownPatch(at: 0, removed: removed, blocks: blocks)];
  }

  @override
  void dispose() {}
}
