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

  Future<void> calculate(int at, int end, String formula) =>
      _write([edit(.value, at: at, end: end, text: formula)]);

  void step(SectionStep write, String after, {String Function()? undo}) {
    _batch = null;
    var applied = false;
    _schedule(() async {
      if (held) return false;
      try {
        if (block == null) await _create();
        await write(block!, view!, version == 0 ? -1 : version);
        applied = true;
      } on Object {
        seen?.forget();
      }
      if (_prefix == 0 && (undo == null || base != after)) {
        base = after;
        version = 0;
      }
      return false;
    });
    if (undo != null) {
      state.undoInput = (restore: () => after = undo(), saved: () => applied);
    }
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

  Future<void> _write(List<BridgeSectionEdit> next) async {
    final local = _prefix == 0
        ? next
        : [for (final e in next) e.move(e.at + _prefix, e.end + _prefix)];
    final after = local.fold<String>(base, (s, e) => e.applyTo(s, _section));
    var edits = local;
    var seq = version;
    var before = base;
    for (var attempt = 0; ; attempt++) {
      if (seq == 0) {
        final read = await state.read(query(kind, page: page, block: block));
        before = _section ? sectionText(read.section) : read.text!;
        seq = read.drawnFrom.single.seq + 1;
        edits = _rebase(local, before, read.section);
      }
      final text = before == base
          ? after
          : edits.fold<String>(before, (s, e) => e.applyTo(s, _section));
      if (edits.isEmpty || !_section && text == before) {
        base = after;
        version = 0;
        return;
      }
      if (edits case [final value]
          when value.kind == .value && value.at < value.end) {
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
        version = before == base ? seq + (done.action.isEmpty ? 0 : 1) : 0;
        base = after;
        return;
      } on String catch (error) {
        if (attempt >= 2 || !blockChanged(error: error)) rethrow;
        seq = 0;
      }
    }
  }

  List<BridgeSectionEdit> _rebase(
    List<BridgeSectionEdit> edits,
    String now,
    List<BridgeParagraph> stored,
  ) {
    var from = base;
    final result = <BridgeSectionEdit>[];
    for (final e in edits) {
      final was = from;
      from = e.applyTo(was, _section);
      final moves = TextMoves(was, now);
      final marker = e.at == e.end && !e.changesText ? 1 : 0;
      var at = moves.placed(e.at + marker) - marker;
      final end = moves.placed(e.end + marker) - marker;
      if (e.at != e.end) {
        String? removed = was.substring(e.at, e.end);
        if (e.marks case [PendingSectionValue chip] when removed == '\uFFFC') {
          removed = chip.expected(stored, at);
        }
        for (final added in moves.added) {
          if (at == added.start && added.end < end) at = added.end;
        }
        if (end < at || now.substring(at, end) != removed) {
          if (e.kind == .value) throw 'The expression changed.';
          state.report('Liquid kept text that changed while you edited it.');
          if (!e.changesText || e.text.isEmpty) continue;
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
