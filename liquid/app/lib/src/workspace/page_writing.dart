import '../editing/text_change.dart';
import '../rust/api/section.dart';
import '../rust/api/workspace.dart';
import 'follow.dart';
import 'page_views.dart';
import 'section/section_model.dart';
import 'workspace_state.dart';
import 'text_edit.dart';

typedef SectionStep = Future<void> Function(
  String block,
  String view,
  int version,
);

String sectionText(List<BridgeParagraph> paragraphs) => paragraphs
    .map(
      (p) =>
          '\n${p.runs.map((r) => r.text.replaceAll('\n', softBreak)).join()}',
    )
    .join();

extension on BridgeSectionEdit {
  bool get changesText => switch (kind) {
    .splice || .insert || .split || .append || .value => true,
    _ => false,
  };

  String applyTo(String before, bool section) {
    if (!changesText) return before;
    final added = switch (kind) {
      .split || .append => '\n',
      .value => '\uFFFC',
      _ => section ? text.replaceAll('\n', softBreak) : text,
    };
    return before.replaceRange(at, end, added);
  }

  BridgeSectionEdit move(int start, int stop) => edit(
    kind,
    at: start,
    end: stop,
    text: text,
    style: style,
    level: level,
    marks: marks,
    callout: callout,
  );
}

class PageDraft(
  final PageViews views,
  var String? block,
  var String? view, {
  final BridgeQueryKind kind = .section,
  var String base = '\n',
  var int version = 1,
}) {
  String get page => views.page;
  WorkspaceState get state => views.state;
  bool get _section => kind == .section;
  SeenChanges? seen;
  void Function(String, String)? created;
  void Function(bool)? saved;
  Future<void>? writing;
  List<BridgeSectionEdit>? _batch;
  final _held = <BridgeSectionEdit>[];
  var substitutions = <(int, int)>[];
  int _prefix = 0;
  bool told = false;
  bool get held => _held.isNotEmpty;

  void send(List<BridgeSectionEdit> edits) {
    if (edits.isNotEmpty) told = false;
    if (held && edits.isNotEmpty && seen?.shown == false) {
      _held.addAll(edits);
      version = 0;
      return;
    }
    if (_batch case final batch? when writing == state.input) {
      batch.addAll(edits);
      return;
    }
    final next = _batch = [...edits];
    _schedule(() async {
      if (_batch == next) _batch = null;
      if (_held.isNotEmpty) next.insertAll(0, _held);
      _held.clear();
      state.heldText.remove(this);
      try {
        if (block == null) await _create(retryText: true);
        await _write(next);
        return next.every((e) => e.kind != .value);
      } on Object catch (error) {
        if (next.any((e) => e.changesText)) {
          _held.addAll(next);
          state.holdText(this, error);
        } else {
          state.refused(error);
        }
        return false;
      }
    });
  }

  Future<void> _create({bool retryText = false}) async {
    final made = await views.write(
      mutation(.addSection, page: page, text: ''),
      const [],
      retryText: retryText,
    );
    block = made.block!;
    view = made.view!;
    views.trackWrites(block!, writing!);
    created?.call(block!, view!);
  }

  void retry() {
    if (held && writing == null) send([]);
  }

  Future<void> calculate(int at, int end, String formula) => _write([
    edit(.value, at: at, end: end, text: formula),
  ], calculating: true);

  void step(SectionStep write, [String? after]) {
    _batch = null;
    _schedule(() async {
      if (held) return false;
      try {
        if (block == null) await _create();
        await write(block!, view!, version == 0 ? -1 : version);
      } on Object {
        seen?.forget();
      }
      if (after != null && _prefix == 0) {
        substitutions = [];
        base = after;
        version = 0;
      }
      return false;
    });
  }

  void _schedule(Future<bool> Function() work) {
    late final Future<void> done;
    done = state.textStep(() async {
      final typed = await work();
      if (writing != done) return;
      writing = null;
      saved?.call(typed);
      if (block case final id?) views.reread(id);
    });
    writing = done;
    state.trackPage(page, done);
    if (block case final id?) views.trackWrites(id, done);
  }

  Future<void> join(BridgeView above, int index) async {
    final read = await state.read(
      query(.section, page: page, block: above.block),
    );
    final upper = sectionText(read.section);
    await views.write(
      mutation(
        .joinSection,
        page: page,
        view: view,
        block: above.block,
        at: index,
        version: read.drawnFrom.single.seq + 1,
      ),
      [above.block, block!],
    );
    block = above.block;
    view = above.id;
    _prefix = upper.length;
    base = upper + base;
    version = 0;
  }

  int get prefix => _prefix;

  Future<void> _write(
    List<BridgeSectionEdit> next, {
    bool calculating = false,
  }) async {
    var from = base;
    for (final (a, b) in substitutions.reversed) {
      from = from.replaceRange(a + _prefix, b + _prefix, '\uFFFC');
    }
    final local = <BridgeSectionEdit>[];
    var pending = substitutions;
    var after = base;
    for (final e in next) {
      final raw = _prefix == 0 ? e : e.move(e.at + _prefix, e.end + _prefix);
      final changed = calculating ? after : raw.applyTo(after, _section);
      var shift = 0;
      if (pending.isNotEmpty) {
        final delta = changed.length - after.length;
        final kept = <(int, int)>[];
        for (final (a, b) in pending) {
          if (b <= e.at) {
            shift += b - a - 1;
            kept.add((a, b));
          } else if (a >= e.end) {
            kept.add((a + delta, b + delta));
          } else {
            if (calculating) return;
            final at = a + _prefix - shift;
            final source = after.substring(a + _prefix, b + _prefix);
            local.add(edit(.splice, at: at, end: at + 1, text: source));
          }
        }
        pending = kept;
      }
      local.add(shift == 0 ? raw : raw.move(raw.at - shift, raw.end - shift));
      after = changed;
    }
    var edits = local;
    var seq = version;
    var before = from;
    for (var attempt = 0; ; attempt++) {
      if (seq == 0) {
        final read = await state.read(query(kind, page: page, block: block));
        before = _section ? sectionText(read.section) : read.text!;
        seq = read.drawnFrom.single.seq + 1;
        edits = before == from ? local : _rebase(local, from, before);
      }
      final text = _section || before == from
          ? after
          : edits.fold<String>(before, (s, e) => e.applyTo(s, _section));
      if (edits.isEmpty || !_section && text == before) {
        version = 0;
        break;
      }
      if (calculating) {
        final value = edits.single;
        edits = [
          edit(.splice, at: value.at, end: value.end),
          value.move(value.at, value.at),
        ];
      }
      final change = _section
          ? mutation(
              .editSection,
              page: page,
              block: block,
              edits: edits,
              version: seq,
            )
          : textEdit(page, block!, before, text, version: seq);
      try {
        final done = await views.write(
          change,
          [block!],
          shownIn: seen,
          retryText: true,
        );
        if (calculating) {
          final e = next.single;
          pending = [...pending, (e.at, e.end)]
            ..sort((a, b) => a.$1.compareTo(b.$1));
        }
        version = pending.isEmpty && before == from
            ? seq + (done.action.isEmpty ? 0 : 1)
            : 0;
        break;
      } on String catch (error) {
        if (attempt >= 2 || !blockChanged(error: error)) rethrow;
        seq = 0;
      }
    }
    substitutions = pending;
    base = after;
  }

  List<BridgeSectionEdit> _rebase(
    List<BridgeSectionEdit> edits,
    String from,
    String now,
  ) {
    final result = <BridgeSectionEdit>[];
    for (final e in edits) {
      final was = from;
      from = e.applyTo(was, _section);
      final moves = TextMoves(was, now);
      final marker = e.at == e.end && !e.changesText ? 1 : 0;
      var at = moves.placed(e.at + marker) - marker;
      final end = moves.placed(e.end + marker) - marker;
      if (e.at != e.end) {
        for (final added in moves.added) {
          if (at == added.start && added.end <= end) at = added.end;
        }
        if (end < at || now.substring(at, end) != was.substring(e.at, e.end)) {
          state.report('Liquid kept text that changed while you edited it.');
          if (e.kind == .value || !e.changesText || e.text.isEmpty) continue;
          at = end;
        }
      }
      final moved = e.move(at, end);
      result.add(moved);
      now = moved.applyTo(now, _section);
    }
    return result;
  }
}
