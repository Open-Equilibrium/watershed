import 'package:flutter/widgets.dart';

import '../../editing/spell_checker.dart';
import '../../spelling/spelling.dart';
import '../page_views.dart';
import '../workspace_state.dart';
import 'section_model.dart';

Iterable<TextRange> skipped(Para para) sync* {
  for (final span in para.marks) {
    if (!growing.contains(span.mark.kind)) {
      yield TextRange(start: span.start, end: span.end);
    }
  }
}

Future<bool> nextSpelling(
  BuildContext context,
  PageViews views,
  int from,
  String? language,
  bool Function() current,
  Future<bool> Function() title,
) async {
  final count = views.count ?? 0;
  try {
    for (var step = 1; step <= count; step++) {
      if (!current()) break;
      final index = (from + step + 1) % (count + 1) - 1;
      if (index < 0) {
        if (await title()) return true;
        continue;
      }
      final view = await views.viewAt(index);
      if (view == null || view.kind != .section || !current()) continue;
      final part = await views.state.read(
        query(.section, page: views.page, block: view.block),
      );
      final paras = part.section.map(Para.of).toList();
      final hidden = SectionModel.outline(paras).hidden;
      var offset = 0;
      for (final (line, para) in paras.indexed) {
        if (!current()) return false;
        final start = offset;
        offset += para.text.length + 1;
        if (hidden[line]) continue;
        final text = prose(para.text, skipped(para));
        if (text.trim().isEmpty) continue;
        final hit = (await checker.check(text, language)).firstOrNull;
        if (hit == null) continue;
        if (!current() || !context.mounted) return false;
        final word = hit.range.textInside(text);
        views.moveCaret(Caret(view.id, start + hit.range.start, select: word));
        await announceSpelling(context, word, hit.language);
        return true;
      }
    }
  } catch (error) {
    if (current()) views.state.report(error.toString());
  }
  return false;
}
