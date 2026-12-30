part of 'section_editor.dart';

class _PageMentions(final SectionEditorState editor, super.state)
    extends WritingMentions {
  Rect place = Rect.zero;
  final asking = OverlayPortalController();
  final writing = FocusNode(debugLabel: 'Ask here');
  @override
  void dispose() {
    writing.dispose();
    super.dispose();
  }

  late String asked;
  late Future<String?> denial;

  @override
  Iterable<MentionChoice> afterPages(String wanted) sync* {
    final known = state.rowAgents?.known.value;
    if (known == null ||
        editor.widget.comments == null ||
        editor.widget.comments!.closed) {
      return;
    }
    for (final agent in known.agents) {
      final live = localAgent(state, known.host, agent.id)?.agent;
      final title = plainAgentName(live?.title, agent.name);
      if (matchesMention(wanted, agent.name, title)) {
        yield (
          name: 'agent:${known.host}/${agent.id}',
          label: title,
          detail: 'Opens a comment',
          kind: MentionKind.agent,
          icon: live?.icon ?? '',
        );
      }
    }
  }

  void close() {
    offer(null);
    clear(editor.model.field.text);
  }

  void typed() {
    final field = editor.model.field;
    final found = follow(field.value, prose: true);
    if (found == null) {
      offer(null);
      return;
    }
    final start = editor.model.at(found.start);
    final marks = editor.model.paras[start.para].marksAt(start.offset);
    if (marks.containsKey(BridgeMarkKind.code) ||
        marks.containsKey(BridgeMarkKind.link)) {
      return close();
    }
    offer(null);

    editor.afterBuild(() {
      if (editor.mounted &&
          editor.focus.hasFocus &&
          trigger == found &&
          field.value.selection.extentOffset == found.end) {
        place = editor.caretRect(start) ?? Rect.zero;
        offer(found.query);
      }
    });
  }

  void take(MentionChoice choice) {
    final found = trigger;
    if (found == null) return;
    final model = editor.model;
    if (model.field.selection.extentOffset != found.end ||
        !model.field.text.startsWith('@${found.query}', found.start)) {
      return close();
    }
    final a = model.at(found.start);
    final b = model.at(found.end);
    close();
    if (choice.kind == .agent) {
      final target = '${choice.name}/${newId()}/${choice.label}';
      _put(a, b, target);
      ask(target);
    } else if (choice.name.isEmpty) {
      unawaited(_pick(a, b, null));
    } else {
      _put(a, b, choice.name);
    }
  }

  void _put(Pos a, Pos b, String target) {
    final model = editor.model;
    editor.select(
      model.change(() {
        final at = model.delete(a, b);
        return target.isEmpty
            ? at
            : model.insert(at, '\uFFFC', {
                .mention: BridgeMark(kind: .mention, url: target),
              });
      }),
    );
    editor.focus.requestFocus();
  }

  String? targetAt(Pos pos) => pos.offset < 0
      ? null
      : editor.model.paras[pos.para]
            .marksAt(pos.offset)[BridgeMarkKind.mention]
            ?.url;

  void open(Pos pos) {
    final target = targetAt(pos);
    if (target == null) return;
    if (target.startsWith('agent:')) {
      unawaited(agentMenu(pos, target));
    } else if (target.startsWith('page:')) {
      editor.widget.onLink?.call('$pageLink${target.substring(5)}');
    } else {
      unawaited(_pick(pos, (para: pos.para, offset: pos.offset + 1), target));
    }
  }

  Future<void> _pick(Pos a, Pos b, String? old) async {
    final anchor = editor._anchor(a, b);
    final target = await pick(
      editor.context,
      editor.caretRect(a)?.bottomLeft ?? place.bottomLeft,
      old,
    );
    if (!editor.mounted) return;
    editor.focus.requestFocus();
    if (target == null || target == old || (target.isEmpty && old == null)) {
      return;
    }
    final resolved = editor._resolve(anchor);
    if (resolved != null && (old == null || targetAt(resolved.$1) == old)) {
      if (old != null && target.isNotEmpty) {
        editor.model.mark(
          resolved.$1,
          resolved.$2,
          BridgeMark(kind: .mention, url: target),
          on: true,
        );
      } else {
        _put(resolved.$1, resolved.$2, target);
      }
    }
  }

  Widget overlay(BuildContext context, OverlayChildLayoutInfo info) =>
      ListenableBuilder(
        listenable: this,
        builder: (context, _) => caretMenu(
          place,
          info.overlaySize,
          340,
          MentionMenu.heightFor(choices),
          MentionMenu(this, take),
        ),
      );

  Widget chip(String target, TextStyle style) {
    if (target.startsWith('agent:')) return agentChip(target, style);
    return MentionChip(state, target, style);
  }
}
