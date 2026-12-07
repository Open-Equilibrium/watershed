import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'session_card_rows.dart';
import 'session_card_settings.dart';

/// T3's editor names, by T3's editor id.
const _editorLabels = {
  'cursor': 'Cursor',
  'trae': 'Trae',
  'kiro': 'Kiro',
  'vscode': 'VS Code',
  'vscode-insiders': 'VS Code Insiders',
  'vscodium': 'VSCodium',
  'zed': 'Zed',
  'antigravity': 'Antigravity',
  'idea': 'IntelliJ IDEA',
  'aqua': 'Aqua',
  'clion': 'CLion',
  'datagrip': 'DataGrip',
  'dataspell': 'DataSpell',
  'goland': 'GoLand',
  'phpstorm': 'PhpStorm',
  'pycharm': 'PyCharm',
  'rider': 'Rider',
  'rubymine': 'RubyMine',
  'rustrover': 'RustRover',
  'webstorm': 'WebStorm',
  'file-manager': 'File Manager',
  'devin': 'Devin',
};

String editorName(String id) => _editorLabels[id] ?? id;

/// Open in editor: the thread's folder opens in the chosen editor on the agent host, as T3's
/// Open in editor control does. The first installed editor is the default until one is chosen.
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
  List<String> _editors = const [];

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    final session = widget.state.session;
    if (session == null) return;
    try {
      final editors = await session.editors();
      if (mounted) setState(() => _editors = editors);
    } on Object catch (error) {
      widget.state.notify(
        NoticeLevel.warning,
        'Could not list the editors: $error',
      );
    }
  }

  Future<void> _open(String editor) async {
    final session = widget.state.session;
    if (session == null) return;
    final name = editorName(editor);
    try {
      await session.openInEditor(editor);
      widget.state.notify(NoticeLevel.info, 'Opened in $name');
    } on Object catch (error) {
      widget.state.notify(
        NoticeLevel.error,
        'Could not open the folder in $name: $error',
      );
    }
  }

  void _choose(String editor) {
    unawaited(widget.settings.change(widget.settings.value.withEditor(editor)));
    unawaited(_open(editor));
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final saved = widget.settings.value.editor;
    final preferred = _editors.contains(saved) ? saved : _editors.firstOrNull;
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
                  preferred == null
                      ? 'Open in editor'
                      : 'Open in ${editorName(preferred)}',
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
