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

class ByParagraph() extends Fake implements BridgeGrowingMarkdown {
  var _tail = '';
  var _done = 0;
  var _open = 0;
  var disposed = false;

  @override
  List<BridgeMarkdownPatch> add({required String piece}) {
    _tail += piece;
    final blocks = ChatMarkdown.read(_tail);
    final patch = BridgeMarkdownPatch(
      at: _done,
      removed: _open,
      blocks: blocks,
    );
    final cut = _tail.lastIndexOf('\n') + 1;
    final done = ChatMarkdown.read(_tail.substring(0, cut)).length;
    _tail = _tail.substring(cut);
    _done += done;
    _open = blocks.length - done;
    return [patch];
  }

  @override
  void dispose() => disposed = true;
}
