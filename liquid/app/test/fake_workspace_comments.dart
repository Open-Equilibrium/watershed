part of 'fake_workspace.dart';

const person = BridgeActor(kind: .person, id: '');

extension _FakeComments on FakeWorkspace {
  BridgeComment _with(
    BridgeComment old, {
    String? text,
    bool? resolved,
    List<BridgeWorker>? asked,
  }) => BridgeComment(
    id: old.id,
    author: old.author,
    host: old.host,
    thread: old.thread,
    at: old.at,
    text: text ?? old.text,
    edited: old.edited || text != null,
    answers: old.answers,
    resolved: resolved ?? old.resolved,
    asked: asked ?? old.asked,
  );

  int _openOn(String page) => (comments[page] ?? const <BridgeComment>[])
      .where((comment) => !comment.resolved)
      .length;

  BridgeComments _commentsOn(BridgeQuery query) {
    final all = comments[query.page] ?? const <BridgeComment>[];
    final listed = [
      for (final top in all)
        if (top.answers == null) ...[
          top,
          for (final answer in all)
            if (answer.answers == top.id) answer,
        ],
    ];
    return BridgeComments(
      open: _openOn(query.page!),
      resolved: all
          .where((comment) => comment.resolved && comment.answers == null)
          .length,
      comments: listed.skip(query.start).take(query.limit).toList(),
    );
  }

  void _commented(String page) {
    _changed(BridgeResource(kind: .comments, page: page));
    if (_rowPlaceOf(page)?.table case final table?) {
      _changed(BridgeResource(kind: .table, block: table));
    }
  }

  void _comment(
    String page,
    String text, {
    required BridgeActor author,
    required String id,
    String? answers,
    String? host,
    String? thread,
  }) {
    final all = comments[page] ??= [];
    all.add(
      BridgeComment(
        id: id,
        author: author,
        host: host,
        thread: thread,
        at: DateTime(2026, 1, 7, 10, 12 + all.length).millisecondsSinceEpoch,
        text: text,
        edited: false,
        answers: answers,
        resolved: false,
        asked: const [],
      ),
    );
    _commented(page);
  }

  BridgeApplied? _commentsMutation(BridgeMutation mutation) {
    final all = comments[mutation.page] ?? const <BridgeComment>[];
    final id = mutation.comment;
    switch (mutation.kind) {
      case .addComment:
        final added = _idOr(mutation.id);
        _comment(
          mutation.page!,
          mutation.text!,
          author: person,
          id: added,
          answers: id,
        );
        return _done(comment: added);
      case .editComment || .resolveComment:
        final edits = mutation.kind == .editComment;
        comments[mutation.page!] = [
          for (final comment in all)
            if (edits && comment.id == id)
              _with(comment, text: mutation.text)
            else if (!edits && (comment.id == id || comment.answers == id))
              _with(comment, resolved: mutation.on_)
            else
              comment,
        ];
      case .deleteComment:
        comments[mutation.page!] = [
          for (final comment in all)
            if (comment.id != id && comment.answers != id) comment,
        ];
      default:
        return null;
    }
    _commented(mutation.page!);
    return _done();
  }
}
