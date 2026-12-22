import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'editor_links.dart';
import 'session_card_rows.dart';
import 'session_card_settings.dart';

class OpenInEditorRow extends StatefulWidget {
  const OpenInEditorRow({
    super.key,
    required this.state,
    required this.settings,
  });

  final SessionState state;
  final SessionCardSettingsController settings;

  @override
  State<OpenInEditorRow> createState() => _OpenInEditorRowState();
}

class _OpenInEditorRowState extends State<OpenInEditorRow> {
  EditorLinks? _links;

  List<String> get _editors => _links?.editors ?? const [];

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    final links = await threadEditors(widget.state);
    if (mounted && links != null) setState(() => _links = links);
  }

  Future<void> _open(String editor) async =>
      _links?.openWith(widget.state, editor);

  void _choose(String editor) {
    unawaited(widget.settings.change(widget.settings.value.withEditor(editor)));
    unawaited(_open(editor));
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final preferred = _links?.preferred(widget.settings.value.editor);
    return Row(
      children: [
        Expanded(
          child: CardRow(
            key: const Key('open-in-editor'),
            onTap: preferred == null ? null : () => unawaited(_open(preferred)),
            children: [
              Icon(LucideIcons.externalLink, size: 16, color: ws.textFaint),
              Flexible(
                child: Text(
                  _links?.unavailable ??
                      (preferred == null
                          ? 'Open in editor'
                          : 'Open in ${editorName(preferred)}'),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
            ],
          ),
        ),
        MenuButton<String>(
          listenable: widget.settings,
          onSelected: _choose,
          entries: (choose) => [
            if (_editors.isEmpty)
              const MenuRow(label: 'No installed editors found')
            else
              for (final id in _editors)
                MenuRow(
                  label: editorName(id),
                  checked: id == preferred,
                  onTap: () => choose(id),
                ),
          ],
          trigger: (open) => LiquidIconButton(
            key: const Key('choose-editor'),
            icon: LucideIcons.chevronDown,
            tooltip: 'Choose editor',
            onPressed: open ?? () {},
          ),
        ),
      ],
    );
  }
}
