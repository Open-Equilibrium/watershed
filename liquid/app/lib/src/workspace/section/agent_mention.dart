part of 'section_editor.dart';

extension on _PageMentions {
  String? handle(AgentName name) {
    final known = state.rowAgents?.known.value;
    return known?.host != name.host
        ? null
        : known?.agents.where((a) => a.id == name.id).firstOrNull?.name;
  }

  String draft(AgentName name) =>
      'ask ${editor.widget.comments?.page} ${name.key}';

  Widget agentChip(String target, TextStyle style) {
    final name = agentName(target);
    final agents = state.rowAgents;
    return ListenableBuilder(
      listenable: Listenable.merge([
        agents?.known,
        agents?.session.agents.list,
      ]),
      builder: (context, _) {
        final live = localAgent(state, name.host, name.id)?.agent;
        final label = live?.title ?? name.title;
        if (agents?.known.value?.host == name.host && handle(name) == null) {
          return Text(
            name.title,
            style: style.copyWith(color: context.ws.textFaint),
          );
        }
        return Row(
          mainAxisSize: .min,
          spacing: 4,
          children: [
            AgentIcon(
              title: label,
              icon: live?.icon ?? '',
              size: style.fontSize ?? 16,
            ),
            Flexible(
              child: Text(
                label,
                style: style.copyWith(color: context.ws.accent),
                maxLines: 1,
                overflow: .ellipsis,
              ),
            ),
          ],
        );
      },
    );
  }

  Pos? locate(String key) {
    for (final (i, para) in editor.model.paras.indexed) {
      for (final span in para.marks) {
        final target = span.mark.url;
        if (span.mark.kind == .mention &&
            target != null &&
            target.startsWith('agent:') &&
            agentName(target).key == key) {
          return (para: i, offset: span.end);
        }
      }
    }
    return null;
  }

  Future<void> agentMenu(Pos pos, String target) async {
    final name = agentName(target);
    final local =
        handle(name) != null &&
        editor.widget.comments != null &&
        !editor.widget.comments!.closed;
    final agents = state.rowAgents;
    final live = localAgent(state, name.host, name.id);
    void at(ValueChanged<Pos> run) {
      if (locate(name.key) case final end?) run(end);
    }

    final host =
        agents?.hosts
            .where((h) => h.environment == name.host)
            .firstOrNull
            ?.shown ??
        state.hostShown(name.host, '');
    final chosen = await showContextMenu<VoidCallback>(
      editor.context,
      editor.caretRect(pos)?.bottomLeft ?? place.bottomLeft,
      (choose) => [
        if (local) ...[
          MenuRow(
            label: 'Ask ${live?.title ?? name.title}…',
            detail: state.commentDrafts.containsKey(draft(name))
                ? 'Draft'
                : null,
            onTap: () => choose(
              () => at((end) {
                editor.place(end);
                ask(target);
              }),
            ),
          ),
          MenuRow(
            label: 'Open Chat',
            onTap: live == null ? null : () => choose(() => agents!.show(live)),
            disabledReason: live == null ? 'This computer is offline' : null,
          ),
        ] else
          MenuHeading(
            agents?.known.value?.host == name.host
                ? 'This agent was removed'
                : 'On $host',
          ),
        MenuRow(
          label: 'Remove',
          onTap: () => choose(
            () => at(
              (end) => _put((para: end.para, offset: end.offset - 1), end, ''),
            ),
          ),
        ),
      ],
    );
    if (editor.mounted) chosen?.call();
  }

  void ask(String target) {
    final name = agentName(target);
    if (handle(name) == null) return;
    asked = target;
    denial = state.workspace.mentionDenial(
      page: editor.widget.comments!.page,
      agent: name.id,
    );
    asking.show();
    writing.requestFocus();
  }

  List<(String, bool)> quote(AgentName name) {
    final pos = locate(name.key);
    if (pos == null) return const [];
    final para = editor.model.paras[pos.para];
    if (para.text.trim() == '\uFFFC') return const [];
    final runs = para.slice(0, para.text.length, workspace: state).runs;
    return runs.map((run) {
      final mark = run.marks
          .where((m) => m.kind == .mention || m.kind == .value)
          .firstOrNull;
      final target = mark?.url ?? '';
      if (target.startsWith('page:')) return (target.substring(5), true);
      if (mark?.kind == .value) return ('', true);
      final shown = target.startsWith('date:')
          ? mentionDay(DateTime.parse(target.substring(5)))
          : mark?.shown ?? '';
      return (run.text.replaceAll('\uFFFC', shown), false);
    }).toList();
  }

  Widget box(BuildContext context, OverlayChildLayoutInfo info) {
    final target = asked;
    final name = agentName(target);
    final pos = locate(name.key);
    final at = (pos == null ? null : editor.caretRect(pos)) ?? place;
    final window = info.overlaySize;
    final block = MatrixUtils.transformRect(
      info.childPaintTransform,
      Offset.zero & info.childSize,
    );
    final width = math.min(block.width, window.width);
    final handleAtOpen = handle(name);
    final initial = '@$handleAtOpen ';
    final comments = editor.widget.comments!;
    void closeBox() {
      asking.hide();
      editor.focus.requestFocus();
    }

    final field = FutureBuilder(
      future: denial,
      builder: (context, snapshot) {
        final reason = snapshot.hasError
            ? 'Could not check the Role'
            : snapshot.data;
        return Column(
          mainAxisSize: .min,
          crossAxisAlignment: .start,
          spacing: WsMetrics.space2,
          children: [
            CommentBox(
              key: const Key('ask here'),
              state: state,
              draft: draft(name),
              initial: initial,
              hint: 'Write a comment…',
              send: 'Comment',
              focusNode: writing,
              onCancel: closeBox,
              canSend: (text) =>
                  snapshot.connectionState == ConnectionState.done &&
                  reason == null &&
                  text.startsWith(initial) &&
                  text.substring(initial.length).trim().isNotEmpty,
              onSend: (text) async {
                if (handle(name) != handleAtOpen || locate(name.key) == null) {
                  return false;
                }
                final passage = quote(name);
                final sent = await comments.add(
                  text,
                  quote: (editor.widget.view?.call() ?? '', name.key, passage),
                );
                if (sent && editor.mounted) {
                  underKey(
                    target,
                    now: () => asking.isShowing ? asked : null,
                    write: closeBox,
                  );
                }
                return sent;
              },
            ),
            Text(
              reason ?? 'Starts when you send it',
              style: smallStyle(context.ws.textMuted),
            ),
          ],
        );
      },
    );
    return caretMenu(
      Rect.fromLTRB(block.left, at.top, block.right, at.bottom),
      window,
      width,
      120,
      SizedBox(
        width: width,
        child: TapRegion(
          onTapOutside: (_) => closeBox(),
          groupId: draft(name),
          child: Material(
            type: .transparency,
            child: FloatingPanel(
              padding: const EdgeInsets.all(WsMetrics.space3),
              child: SingleChildScrollView(child: field),
            ),
          ),
        ),
      ),
    );
  }
}
