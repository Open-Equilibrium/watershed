import '../found_text.dart';
import '../session/assistant_citation.dart';
import '../session/session_state.dart';
import '../workspace/markdown_view.dart';
import 'plan_text.dart';
import 'sent_text.dart';

typedef _Match = ({ItemView item, int nth});

class ChatFind() {
  final place = FoundPlace();

  RegExp? pattern;
  var _matches = const <_Match>[];
  var _at = 0;
  var _isExact = false;
  final _read = <int, ({String text, List<String> blocks})>{};

  int get count => _matches.length;

  ItemView? get item => _matches.isEmpty ? null : _matches[_at].item;

  bool get isExact => _isExact;

  String label({required bool whole}) => pattern == null
      ? ''
      : '${_matches.isEmpty ? 0 : _at + 1}/$count${whole ? '' : '+'}';

  int? activeIn(ItemView item) =>
      this.item?.id == item.id ? _matches[_at].nth : null;

  void search(
    String query,
    List<ItemView> items,
    bool Function(ItemView) past, {
    FoundNear? near,
  }) {
    final needle = query.trim();
    pattern = needle.isEmpty
        ? null
        : RegExp(RegExp.escape(needle), caseSensitive: false, unicode: true);
    _matches = _find(items);
    final from = near == null
        ? _matches.indexWhere((match) => !past(match.item))
        : _nearest(items, near);
    _at = from < 0 ? 0 : from;
  }

  int _nearest(List<ItemView> items, FoundNear near) {
    final before = _bare(near.before);
    final after = _bare(near.after);
    var best = -1;
    var at = -1;
    var index = 0;
    _isExact = false;
    for (final item in items) {
      final said = (item.kind == .userMessage) == near.fromPerson;
      for (final block in _blocks(item)) {
        for (final match in pattern!.allMatches(block)) {
          if (said) {
            final shared =
                _shared(
                  _bare(block.substring(0, match.start)).reversed.toList(),
                  before.reversed.toList(),
                ) +
                _shared(_bare(block.substring(match.end)), after);
            if (shared >= best) {
              best = shared;
              _isExact = shared == before.length + after.length;
              at = index;
            }
          }
          index++;
        }
      }
    }
    return at;
  }

  static List<String> _bare(String text) => text
      .toLowerCase()
      .replaceAll(RegExp(r'[^\p{L}\p{N}]', unicode: true), '')
      .split('');

  static int _shared(List<String> left, List<String> right) {
    var at = 0;
    while (at < left.length && at < right.length && left[at] == right[at]) {
      at++;
    }
    return at;
  }

  void refresh(List<ItemView> items, {FoundNear? near}) {
    final before = _matches.isEmpty ? null : _matches[_at];
    _matches = _find(items);
    final at = near != null
        ? _nearest(items, near)
        : _matches.indexWhere(
            (match) =>
                match.item.id == before?.item.id && match.nth == before?.nth,
          );
    final last = _matches.isEmpty ? 0 : count - 1;
    _at = at >= 0
        ? at
        : before == null
        ? last
        : _at.clamp(0, last);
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

  static List<String> _planTexts(PlanText plan) => [
    plan.title,
    ...chatMarkdownTexts(plan.body),
  ];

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
      .userMessage => [sentPlainText(splitAssistantCitations(text).body)],
      .assistantMessage => chatMarkdownTexts(text),
      .proposedPlan => _planTexts(PlanText(text)),
      _ => const <String>[],
    };
    _read[item.id] = (text: text, blocks: blocks);
    return blocks;
  }
}
