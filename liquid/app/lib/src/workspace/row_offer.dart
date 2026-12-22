import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../menu.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'lookup.dart';
import 'row_id.dart';
import 'section/section_editor.dart';
import 'section/section_links.dart';
import 'section/section_model.dart';
import 'workspace_state.dart';

typedef _Word = ({int para, int start, int end, String text});

class RowOffer extends StatefulWidget {
  const RowOffer({
    super.key,
    required this.state,
    required this.model,
    required this.editor,
    required this.child,
  });

  final WorkspaceState state;
  final SectionModel model;
  final SectionEditorState? Function() editor;
  final Widget child;

  @override
  State<RowOffer> createState() => RowOfferState();
}

class RowOfferState extends State<RowOffer> {
  final _shown = OverlayPortalController();
  var _hits = const <BridgeHit>[];
  var _at = 0;
  _Word? _word;
  var _place = Rect.zero;
  (int, int)? _left;
  int _asked = 0;

  void typed() => afterBuild(() => unawaited(_look()));

  void moved() {
    if (_word != null) typed();
  }

  void close() {
    _asked++;
    _word = null;
    if (_shown.isShowing) _shown.hide();
  }

  _Word? _typedId() {
    final editor = widget.editor();
    if (editor == null || !editor.focus.hasFocus || !editor.collapsed) {
      return null;
    }
    final (:para, :offset) = editor.caret;
    if (para >= widget.model.paras.length) return null;
    final text = widget.model.paras[para].text;
    if (offset > text.length) return null;
    final found = idBefore(text.substring(0, offset));
    if (found == null || editor.linkAt((para: para, offset: found)) != null) {
      return null;
    }
    return (
      para: para,
      start: found,
      end: offset,
      text: text.substring(found, offset),
    );
  }

  Future<void> _look() async {
    final word = _typedId();
    if (word == null) return close();
    if (_left == (word.para, word.start)) return;
    _left = null;
    final asked = ++_asked;
    final List<BridgeHit> hits;
    try {
      hits = (await widget.state.read(
        query(BridgeQueryKind.rowsWithId, search: word.text),
      )).hits;
    } on Object catch (error) {
      if (mounted) widget.state.readFailed(error);
      return;
    }
    if (!mounted || asked != _asked) return;
    if (_typedId() != word) return;
    final known = [
      for (final hit in hits)
        if (hit.rowPage != null && hit.shownId != null) hit,
    ];
    final place = widget.editor()?.caretRect((
      para: word.para,
      offset: word.start,
    ));
    if (known.isEmpty || place == null) return close();
    setState(() {
      _place = place;
      _word = word;
      _hits = known;
      _at = 0;
    });
    _shown.show();
  }

  void _leave() {
    if (_word case final word?) _left = (word.para, word.start);
    close();
  }

  void _take(int index) {
    final word = _word;
    final editor = widget.editor();
    if (word == null || editor == null || index >= _hits.length) {
      return _leave();
    }
    final hit = _hits[index];
    final place = hit.rowPage!;
    close();
    editor.setLink(
      (para: word.para, start: word.start, end: word.end, url: ''),
      (
        title: '${hit.shownId} ${titled(place.title)}',
        url: '$pageLink${place.page}',
      ),
    );
  }

  Picker get _picker => Picker(
    count: _hits.length + 1,
    chosen: _at,
    onChoose: (index) => setState(() => _at = index),
    onTake: _take,
    onEscape: _leave,
    width: 360,
  );

  KeyEventResult key(KeyEvent event) =>
      _shown.isShowing ? _picker.key(event) : KeyEventResult.ignored;

  @override
  Widget build(BuildContext context) => OverlayPortal.overlayChildLayoutBuilder(
    controller: _shown,
    overlayChildBuilder: (context, info) {
      final ws = context.ws;
      final faint = smallStyle(ws.textFaint);
      final window = info.overlaySize;
      final up = menuRoom(
        _place,
        window,
        Menu.heightOf([
          for (var row = 0; row <= _hits.length; row++)
            const MenuRow(label: ''),
        ]),
      ).up;
      return Positioned(
        left: _place.left.clamp(0, window.width - 360),
        top: up ? null : _place.bottom + 4,
        bottom: up ? window.height - _place.top + 4 : null,
        child: TextFieldTapRegion(
          child: KeyedSubtree(
            key: const Key('row offer'),
            child: _picker.menu(
              framed: true,
              (index, take) => index < _hits.length
                  ? MenuRow(
                      icon: LucideIcons.fileText,
                      lead: _hits[index].shownId,
                      label: titled(_hits[index].rowPage!.title),
                      trailing: index == _at ? Text('⏎', style: faint) : null,
                      onTap: take,
                    )
                  : MenuRow(
                      label: 'Leave as text',
                      trailing: Text('Esc', style: faint),
                      onTap: take,
                    ),
            ),
          ),
        ),
      );
    },
    child: widget.child,
  );
}
