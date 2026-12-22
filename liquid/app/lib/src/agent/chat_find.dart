import '../found_text.dart';
import '../rust/api/events.dart';
import '../session/assistant_citation.dart';
import '../session/session_state.dart';
import '../workspace/markdown_view.dart';
import 'sent_text.dart';

typedef _Match = ({ItemView item, int nth});

class ChatFind {
  final place = FoundPlace();

  RegExp? pattern;
  var _matches = const <_Match>[];
  var _at = 0;
  final _read = <int, ({String text, List<String> blocks})>{};

  int get count => _matches.length;

  ItemView? get item => _matches.isEmpty ? null : _matches[_at].item;

  String get label => pattern == null
      ? ''
      : _matches.isEmpty
      ? '0/0'
      : '${_at + 1}/$count';

  int? activeIn(ItemView item) =>
      this.item?.id == item.id ? _matches[_at].nth : null;

  void search(
    String query,
    List<ItemView> items,
    bool Function(ItemView) past,
  ) {
    final needle = query.trim();
    pattern = needle.isEmpty
        ? null
        : RegExp(RegExp.escape(needle), caseSensitive: false, unicode: true);
    _matches = _find(items);
    final from = _matches.indexWhere((match) => !past(match.item));
    _at = from < 0 ? 0 : from;
  }

  void refresh(List<ItemView> items) {
    final before = _matches.isEmpty ? null : _matches[_at];
    _matches = _find(items);
    final at = _matches.indexWhere(
      (match) => match.item.id == before?.item.id && match.nth == before?.nth,
    );
    _at = at >= 0 ? at : _at.clamp(0, _matches.isEmpty ? 0 : count - 1);
  }

  void step(int by) {
    if (_matches.isNotEmpty) _at = (_at + by) % count;
  }

  List<_Match> _find(List<ItemView> items) {
    final pattern = this.pattern;
    if (pattern == null) {
      _read.clear();
      return const [];
    }
    final matches = <_Match>[];
    for (final item in items) {
      var nth = 0;
      for (final block in _blocks(item)) {
        for (final _ in pattern.allMatches(block)) {
          matches.add((item: item, nth: nth++));
        }
      }
    }
    return matches;
  }

  List<String> _blocks(ItemView item) {
    final text = item.sent.value ?? item.text.value;
    if (text.isEmpty || item.turnEnd != null || item.render.value != null) {
      return const [];
    }
    if (_read[item.id] case final read? when read.text == text) {
      return read.blocks;
    }
    final blocks = switch (item.kind) {
      _ when item.sent.value != null => chatMarkdownTexts(text),
      BridgeItemKind.userMessage => [
        sentPlainText(splitAssistantCitations(text).body),
      ],
      BridgeItemKind.assistantMessage ||
      BridgeItemKind.proposedPlan => chatMarkdownTexts(text),
      _ => const <String>[],
    };
    _read[item.id] = (text: text, blocks: blocks);
    return blocks;
  }
}
