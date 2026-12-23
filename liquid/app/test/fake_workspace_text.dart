part of 'fake_workspace.dart';

const marker = ' ';

extension FakeSections on FakeWorkspace {
  List<String> paragraphsOf(String block) =>
      texts[block]!.substring(1).split(marker);

  List<String> shownParagraphsOf(String block) {
    final marks = [...?textMarks[block]]..sort((a, b) => a.$1.compareTo(b.$1));
    final shown = [
      for (final (_, _, mark) in marks)
        if (mark.kind == BridgeMarkKind.value) mark.shown ?? '',
    ];
    var next = 0;
    return [
      for (final paragraph in paragraphsOf(block))
        paragraph.replaceAllMapped('\u{fffc}', (_) => shown[next++]),
    ];
  }

  List<BridgeParagraph> _section(String block) {
    final paragraphs = <BridgeParagraph>[];
    final indents = _indentsOf(block);
    var start = 1;
    for (final (index, text) in paragraphsOf(block).indexed) {
      List<BridgeMark> at(int offset) => [
        for (final (from, to, mark)
            in textMarks[block] ?? const <(int, int, BridgeMark)>[])
          if (from <= start + offset && start + offset < to) mark,
      ];
      final runs = <BridgeRun>[];
      for (var offset = 0; offset < text.length;) {
        final marks = at(offset);
        var end = offset + 1;
        while (end < text.length && listEquals(at(end), marks)) {
          end++;
        }
        runs.add(BridgeRun(text: text.substring(offset, end), marks: marks));
        offset = end;
      }
      paragraphs.add(
        BridgeParagraph(
          id: '$block/$index',
          style: paraStyles[block]![index],
          indent: indents[index],
          runs: runs,
        ),
      );
      start += text.length + 1;
    }
    return paragraphs;
  }

  List<int> _indentsOf(String block) {
    final count = paragraphsOf(block).length;
    final kept = paraIndents[block] ?? const [];
    return paraIndents[block] = [
      for (var index = 0; index < count; index++)
        index < kept.length ? kept[index] : 0,
    ];
  }

  void _shiftMarks(String block, int at, int removed, int added) {
    final marks = textMarks[block];
    if (marks == null) return;
    int moved(int offset) => offset <= at
        ? offset
        : offset < at + removed
        ? at
        : offset - removed + added;
    textMarks[block] = [
      for (final (from, to, mark) in marks)
        if (moved(from) < (to <= at ? to : moved(to)))
          (moved(from), to <= at ? to : moved(to), mark),
    ];
  }

  void _markText(String block, BridgeSectionEdit edit) {
    final kinds = edit.kind == BridgeSectionEditKind.clear
        ? BridgeMarkKind.values.toSet()
        : {for (final mark in edit.marks) mark.kind};
    final marks = <(int, int, BridgeMark)>[
      for (final (from, to, mark)
          in textMarks[block] ?? const <(int, int, BridgeMark)>[])
        if (!kinds.contains(mark.kind) || to <= edit.at || from >= edit.end)
          (from, to, mark)
        else ...[
          if (from < edit.at) (from, edit.at, mark),
          if (to > edit.end) (edit.end, to, mark),
        ],
      if (edit.kind == BridgeSectionEditKind.mark)
        for (final mark in edit.marks) (edit.at, edit.end, mark),
    ];
    textMarks[block] = marks;
  }

  int _paragraphAt(String block, int at) =>
      marker.allMatches(texts[block]!.substring(0, at + 1)).length - 1;

  int _endOf(String text, int at) {
    final next = text.indexOf(marker, at + 1);
    return next < 0 ? text.length : next;
  }

  String _newSection(
    String page,
    int at,
    List<String> lines, [
    List<BridgeTextStyle>? styles,
    String? id,
  ]) {
    final view = _newView(BridgeBlockKind.section, id: id);
    texts[view.block] = marker + lines.join(marker);
    paraStyles[view.block] =
        styles ?? [for (final _ in lines) BridgeTextStyle.paragraph];
    views[page]!.insert(at, view);
    _viewsChanged(page);
    return view.id;
  }

  void _edit(String block, BridgeSectionEdit edit) {
    final text = texts[block]!;
    final styles = paraStyles[block]!;
    final indents = _indentsOf(block);
    switch (edit.kind) {
      case BridgeSectionEditKind.splice:
        if (edit.at < 1 || edit.end > text.length) throw 'out of range';
        final removed = marker.allMatches(text.substring(edit.at, edit.end));
        final first = marker.allMatches(text.substring(0, edit.at)).length;
        styles.removeRange(first, first + removed.length);
        indents.removeRange(first, first + removed.length);
        texts[block] = text.replaceRange(edit.at, edit.end, edit.text);
        _shiftMarks(block, edit.at, edit.end - edit.at, edit.text.length);
        if (edit.marks.isNotEmpty) {
          _markText(
            block,
            BridgeSectionEdit(
              kind: BridgeSectionEditKind.mark,
              at: edit.at,
              end: edit.at + edit.text.length,
              text: '',
              style: edit.style,
              marks: edit.marks,
              level: 0,
            ),
          );
        }
      case BridgeSectionEditKind.insert:
        if (edit.at < 1 || edit.at > text.length) throw 'out of range';
        texts[block] = text.replaceRange(edit.at, edit.at, edit.text);
        _shiftMarks(block, edit.at, 0, edit.text.length);
        if (edit.marks.isNotEmpty) {
          _markText(
            block,
            BridgeSectionEdit(
              kind: BridgeSectionEditKind.mark,
              at: edit.at,
              end: edit.at + edit.text.length,
              text: '',
              style: edit.style,
              marks: edit.marks,
              level: 0,
            ),
          );
        }
      case BridgeSectionEditKind.split:
        final above = text[edit.at - 1] == marker;
        final at = above ? edit.at - 1 : edit.at;
        final index = _paragraphAt(block, edit.at - 1) + (above ? 0 : 1);
        texts[block] = text.replaceRange(at, at, marker);
        _shiftMarks(block, at, 0, 1);
        styles.insert(index, edit.style);
        indents.insert(index, indents[_paragraphAt(block, edit.at - 1)]);
      case BridgeSectionEditKind.indent:
        if (text[edit.at] != marker) throw 'out of range';
        indents[_paragraphAt(block, edit.at)] = edit.level;
      case BridgeSectionEditKind.append:
        texts[block] = text + marker;
        styles.add(edit.style);
      case BridgeSectionEditKind.style:
        if (text[edit.at] != marker) throw 'out of range';
        styles[_paragraphAt(block, edit.at)] = edit.style;
      case BridgeSectionEditKind.mark ||
          BridgeSectionEditKind.unmark ||
          BridgeSectionEditKind.clear:
        _markText(block, edit);
      case BridgeSectionEditKind.value:
        final shown = computed[edit.text] ?? '';
        if (edit.at < 1 || edit.at > text.length) throw 'out of range';
        texts[block] = text.replaceRange(edit.at, edit.at, '\u{fffc}');
        _shiftMarks(block, edit.at, 0, 1);
        _markText(
          block,
          BridgeSectionEdit(
            kind: BridgeSectionEditKind.mark,
            at: edit.at,
            end: edit.at + 1,
            text: '',
            style: edit.style,
            marks: [
              BridgeMark(
                kind: BridgeMarkKind.value,
                formula: edit.text,
                shown: shown,
              ),
            ],
            level: 0,
          ),
        );
    }
  }

  int _viewAt(String page, String view) {
    final at = views[page]!.indexWhere((shown) => shown.id == view);
    if (at < 0) throw 'not found';
    return at;
  }

  void _join(String page, int upper) {
    final shown = views[page]!;
    final (above, below) = (shown[upper].block, shown[upper + 1].block);
    texts[above] = texts[above]! + texts.remove(below)!;
    paraStyles[above]!.addAll(paraStyles.remove(below)!);
    shown.removeAt(upper + 1);
    _viewsChanged(page);
    _changed(
      BridgeResource(kind: BridgeResourceKind.block, page: page, block: above),
    );
  }

  bool _joinable(String page, int upper) {
    final shown = views[page]!;
    return upper >= 0 &&
        upper + 1 < shown.length &&
        shown[upper].kind == BridgeBlockKind.section &&
        shown[upper + 1].kind == BridgeBlockKind.section;
  }

  BridgeApplied? _textMutation(BridgeMutation mutation) {
    final page = mutation.page;
    switch (mutation.kind) {
      case BridgeMutationKind.addSection:
        final view = _newView(BridgeBlockKind.section, id: mutation.id);
        final lines = mutation.text!.split('\n');
        texts[view.block] = marker + lines.join(marker);
        paraStyles[view.block] = [
          for (final _ in lines) BridgeTextStyle.paragraph,
        ];
        return _placeView(mutation, view);
      case BridgeMutationKind.editSection:
        if (_kindOf(page!, mutation.block!) != BridgeBlockKind.section) {
          throw 'not found';
        }
        for (final edit in mutation.edits) {
          _edit(mutation.block!, edit);
        }
        _changed(_blockResource(mutation));
        return _done();
      case BridgeMutationKind.breakSection:
        final at = _viewAt(page!, mutation.view!);
        final block = views[page]![at].block;
        final text = texts[block]!;
        if (text[mutation.at] != marker) throw 'out of range';
        final index = _paragraphAt(block, mutation.at);
        final end = _endOf(text, mutation.at);
        final styles = paraStyles[block]!;
        String? made;
        if (mutation.at == 0) {
          if (end < text.length) {
            texts[block] = text.substring(end);
            styles.removeAt(0);
          } else {
            texts[block] = marker;
            styles[0] = BridgeTextStyle.paragraph;
          }
        } else {
          final rest = end < text.length
              ? text.substring(end + 1).split(marker)
              : [''];
          final moved = end < text.length
              ? styles.sublist(index + 1)
              : [BridgeTextStyle.paragraph];
          texts[block] = text.substring(0, mutation.at);
          styles.removeRange(index, styles.length);
          made = _newSection(page, at + 1, rest, moved, mutation.id);
        }
        _changed(
          BridgeResource(
            kind: BridgeResourceKind.block,
            page: page,
            block: block,
          ),
        );
        return _done(
          block: made == null ? null : views[page]![at + 1].block,
          view: made,
        );
      case BridgeMutationKind.pasteMarkdown:
        var at = _viewAt(page!, mutation.view!);
        final block = views[page]![at].block;
        final text = texts[block]!;
        if (text[mutation.at] != marker) throw 'out of range';
        var tail = views[page]![at].id;
        if (mutation.at > 0) {
          final index = _paragraphAt(block, mutation.at);
          tail = _newSection(
            page,
            at + 1,
            text.substring(mutation.at + 1).split(marker),
            paraStyles[block]!.sublist(index),
          );
          texts[block] = text.substring(0, mutation.at);
          paraStyles[block]!.removeRange(index, paraStyles[block]!.length);
          at++;
        }
        final code = _newView(BridgeBlockKind.code, id: mutation.id);
        texts[code.block] = mutation.text!;
        views[page]!.insert(at, code);
        _viewsChanged(page);
        _changed(
          BridgeResource(
            kind: BridgeResourceKind.block,
            page: page,
            block: block,
          ),
        );
        return _done(view: tail);
      case BridgeMutationKind.joinSection:
        final at = _viewAt(page!, mutation.view!);
        if (!_joinable(page, at - 1)) throw 'a Section starts here';
        _join(page, at - 1);
        return _done();
      case BridgeMutationKind.turnIntoCode || BridgeMutationKind.turnIntoMath:
        final at = _viewAt(page!, mutation.view!);
        final block = views[page]![at].block;
        final text = texts[block]!;
        if (text[mutation.at] != marker) throw 'out of range';
        final index = _paragraphAt(block, mutation.at);
        final end = _endOf(text, mutation.at);
        final view = _newView(
          mutation.kind == BridgeMutationKind.turnIntoCode
              ? BridgeBlockKind.code
              : BridgeBlockKind.math,
          id: mutation.id,
        );
        texts[view.block] = text.substring(mutation.at + 1, end);
        views[page]!.insert(at + 1, view);
        if (end < text.length) {
          _newSection(
            page,
            at + 2,
            text.substring(end + 1).split(marker),
            paraStyles[block]!.sublist(index + 1),
          );
        }
        if (mutation.at == 0) {
          views[page]!.removeAt(at);
          texts.remove(block);
          paraStyles.remove(block);
        } else {
          texts[block] = text.substring(0, mutation.at);
          paraStyles[block]!.removeRange(index, paraStyles[block]!.length);
          _changed(
            BridgeResource(
              kind: BridgeResourceKind.block,
              page: page,
              block: block,
            ),
          );
        }
        _viewsChanged(page);
        return _done(block: view.block, view: view.id);
      case BridgeMutationKind.turnIntoText:
        final kind = _kindOf(page!, mutation.block!);
        if (kind != BridgeBlockKind.code && kind != BridgeBlockKind.math) {
          throw 'not found';
        }
        final shown = views[page]!;
        var at = shown.indexWhere((view) => view.block == mutation.block);
        final lines = texts[mutation.block]!.split('\n');
        texts[mutation.block!] = marker + lines.join(marker);
        paraStyles[mutation.block!] = [
          for (final _ in lines) BridgeTextStyle.paragraph,
        ];
        shown[at] = _withView(shown[at], kind: BridgeBlockKind.section);
        languages.remove(mutation.block);
        if (_joinable(page, at - 1)) _join(page, --at);
        if (_joinable(page, at)) _join(page, at);
        _viewsChanged(page);
        _changed(_blockResource(mutation));
        return _done(block: shown[at].block, view: shown[at].id);
      case BridgeMutationKind.editText:
        final text = texts[mutation.block]!;
        texts[mutation.block!] = text.replaceRange(
          mutation.at,
          mutation.at + mutation.delete,
          mutation.text!,
        );
        _changed(_blockResource(mutation));
        return _done();
      case BridgeMutationKind.setCodeLanguage:
        if (_kindOf(page!, mutation.block!) != BridgeBlockKind.code) {
          throw 'not found';
        }
        if (mutation.text!.isEmpty) {
          languages.remove(mutation.block);
        } else {
          languages[mutation.block!] = mutation.text!;
        }
        _changed(_blockResource(mutation));
        return _done();
      default:
        return null;
    }
  }
}
