import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'agent/session_card_settings.dart';
import 'appearance.dart';
import 'settings/client_pages.dart';
import 'settings/host_pages.dart';
import 'settings/host_settings_pane.dart';
import 'agent/local_model_pane.dart' show localModelTexts;
import 'settings/look_rows.dart';
import 'settings/projects_pane.dart';
import 'settings/providers_pane.dart';
import 'settings/source_control_pane.dart';
import 'settings/worktrees_pane.dart';
import 'controls.dart';
import 'settings_file.dart';
import 'shortcuts/keymap.dart';
import 'shortcuts/shortcut_store.dart';
import 'settings/shortcuts_page.dart';
import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';
import 'workspace/automations.dart' show DialogHeader;

enum SettingsSection {
  general('General'),
  appearance('Appearance'),
  chat('Chat'),
  diffs('Diffs & pull requests'),
  shortcuts('Shortcuts'),
  localModel('Local model'),
  providers('Providers'),
  threads('Threads'),
  roles('Roles'),
  scheduledTasks('Scheduled tasks'),
  projects('Projects'),
  sourceControl('Source control & issues'),
  worktrees('Worktrees'),
  agentHosts('Agent hosts'),
  labs('Labs'),
  archive('Archive');

  const SettingsSection(this.label);

  final String label;
}

const _groups = [
  (
    'Preferences',
    [
      SettingsSection.general,
      SettingsSection.appearance,
      SettingsSection.chat,
      SettingsSection.diffs,
      SettingsSection.shortcuts,
      SettingsSection.localModel,
    ],
  ),
  (
    'Agents',
    [
      SettingsSection.providers,
      SettingsSection.threads,
      SettingsSection.roles,
      SettingsSection.scheduledTasks,
    ],
  ),
  (
    'Code',
    [
      SettingsSection.projects,
      SettingsSection.sourceControl,
      SettingsSection.worktrees,
    ],
  ),
  ('Connections', [SettingsSection.agentHosts]),
  ('More', [SettingsSection.labs, SettingsSection.archive]),
];

const _settingTexts = {
  SettingsSection.general: notificationsTexts,
  SettingsSection.appearance: [
    ...lookTexts,
    SettingText(timeFormatTitle, timeFormatNote),
    SettingText(usageConsumedTitle, usageConsumedNote),
  ],
  SettingsSection.localModel: localModelTexts,
  SettingsSection.providers: providersTexts,
  SettingsSection.threads: threadsTexts,
  SettingsSection.sourceControl: sourceControlTexts,
  SettingsSection.chat: chatTexts,
  SettingsSection.diffs: diffsTexts,
  SettingsSection.worktrees: worktreesTexts,
  SettingsSection.projects: projectsTexts,
  SettingsSection.labs: labsTexts,
};

class SettingsPage extends StatefulWidget {
  const SettingsPage({
    super.key,
    required this.shortcuts,
    required this.section,
    required this.onSection,
    required this.onClose,
    required this.saveFailure,
    required this.onDismissSaveFailure,
    this.appearance,
    this.cardSettings,
    this.general,
    this.providers,
    this.threads,
    this.chat,
    this.diffs,
    this.sourceControl,
    this.worktrees,
    this.projects,
    this.agentHosts,
    this.labs,
    this.archive,
    this.roles,
    this.scheduledTasks,
    this.localModel,
  });

  final ShortcutController shortcuts;

  final SettingsSection section;
  final ValueChanged<SettingsSection> onSection;
  final VoidCallback onClose;

  final ValueListenable<SaveFailure?> saveFailure;
  final VoidCallback onDismissSaveFailure;

  final AppearanceController? appearance;

  final SessionCardSettingsController? cardSettings;

  final Widget? general;
  final Widget? providers;
  final Widget? threads;
  final Widget? chat;
  final Widget? diffs;
  final Widget? sourceControl;
  final Widget? worktrees;
  final Widget? projects;
  final Widget? agentHosts;
  final Widget? labs;
  final Widget? archive;
  final Widget? roles;
  final Widget? scheduledTasks;
  final Widget? localModel;

  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState extends State<SettingsPage> {
  final _focus = FocusNode(debugLabel: 'settings');
  final _search = TextEditingController();
  String _query = '';
  SettingText? _searched;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _focus.requestFocus());
  }

  @override
  void dispose() {
    _focus.dispose();
    _search.dispose();
    super.dispose();
  }

  void _escape() {
    if (widget.saveFailure.value != null) {
      widget.onDismissSaveFailure();
    } else {
      widget.onClose();
    }
  }

  Widget? _page(SettingsSection section) => switch (section) {
    SettingsSection.general => widget.general,
    SettingsSection.appearance => switch (widget.appearance) {
      final appearance? => AppearancePane(
        appearance: appearance,
        cardSettings: widget.cardSettings,
        lookRows: (look, onChanged) =>
            LookRows(look: look, onChanged: onChanged),
      ),
      null => null,
    },
    SettingsSection.shortcuts => ShortcutsPane(shortcuts: widget.shortcuts),
    SettingsSection.localModel => widget.localModel,
    SettingsSection.providers => widget.providers,
    SettingsSection.threads => widget.threads,
    SettingsSection.roles => widget.roles,
    SettingsSection.scheduledTasks => widget.scheduledTasks,
    SettingsSection.chat => widget.chat,
    SettingsSection.diffs => widget.diffs,
    SettingsSection.sourceControl => widget.sourceControl,
    SettingsSection.worktrees => widget.worktrees,
    SettingsSection.projects => widget.projects,
    SettingsSection.agentHosts => widget.agentHosts,
    SettingsSection.labs => widget.labs,
    SettingsSection.archive => widget.archive,
  };

  List<(String, SettingsSection, SettingText?)> _found() => [
    for (final section in SettingsSection.values)
      if (_page(section) != null) ...[
        if (section.label.toLowerCase().contains(_query))
          (section.label, section, null),
        for (final text in _settingTexts[section] ?? const <SettingText>[])
          if (text.title.toLowerCase().contains(_query) ||
              text.description.toLowerCase().contains(_query))
            (text.title, section, text),
      ],
  ];

  void _open(SettingsSection section, [SettingText? setting]) {
    _search.clear();
    setState(() {
      _query = '';
      _searched = setting;
    });
    widget.onSection(section);
  }

  Widget _navItem(SettingsSection section) {
    final ws = context.ws;
    return Semantics(
      selected: widget.section == section,
      child: Shortcuts(
        shortcuts: activateKeys,
        child: InkWell(
          key: Key('settings ${section.name}'),
          onTap: () => _open(section),
          borderRadius: BorderRadius.circular(WsMetrics.radius),
          child: Ink(
            height: WsMetrics.rowNav,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
            decoration: BoxDecoration(
              color: widget.section == section ? ws.selected : null,
              borderRadius: BorderRadius.circular(WsMetrics.radius),
            ),
            child: Align(
              alignment: Alignment.centerLeft,
              child: Text(
                section.label,
                style: const TextStyle(fontWeight: WsMetrics.fwMedium),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _groupList() => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      for (final (index, (heading, sections)) in _groups.indexed)
        if (sections.any((section) => _page(section) != null)) ...[
          Padding(
            padding: EdgeInsets.only(
              top: index == 0 ? 0 : WsMetrics.space4,
              bottom: WsMetrics.space2,
            ),
            child: Text(
              heading,
              style: TextStyle(
                color: context.ws.textFaint,
                fontSize: WsMetrics.fsSmall,
              ),
            ),
          ),
          for (final section in sections)
            if (_page(section) != null) _navItem(section),
        ],
    ],
  );

  Widget _results() {
    final ws = context.ws;
    final found = _found();
    if (found.isEmpty) {
      return Text(
        'No results',
        style: TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsSmall),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (title, section, setting) in found)
          InkWell(
            onTap: () => _open(section, setting),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(title),
                  if (title != section.label)
                    Text(
                      section.label,
                      style: TextStyle(
                        color: ws.textFaint,
                        fontSize: WsMetrics.fsSmall,
                      ),
                    ),
                ],
              ),
            ),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return CallbackShortcuts(
      bindings: {escapeKey: _escape},
      child: Focus(
        focusNode: _focus,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Container(
              key: const Key('settings-nav'),
              width: 200,
              padding: const EdgeInsets.all(WsMetrics.space4),
              decoration: BoxDecoration(
                color: ws.subtle,
                border: Border(right: BorderSide(color: ws.border)),
              ),
              child: Material(
                type: MaterialType.transparency,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    TextField(
                      key: const Key('settings-search'),
                      controller: _search,
                      decoration: const InputDecoration(
                        hintText: 'Search settings',
                        isDense: true,
                      ),
                      onChanged: (text) =>
                          setState(() => _query = text.trim().toLowerCase()),
                    ),
                    const SizedBox(height: WsMetrics.space3),
                    Expanded(
                      child: SingleChildScrollView(
                        child: _query.isEmpty ? _groupList() : _results(),
                      ),
                    ),
                  ],
                ),
              ),
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  ValueListenableBuilder(
                    valueListenable: widget.saveFailure,
                    builder: (context, failure, _) => failure == null
                        ? const SizedBox.shrink()
                        : _SaveNotice(
                            text: failure.text,
                            onDismiss: widget.onDismissSaveFailure,
                          ),
                  ),
                  Expanded(
                    child: SettingsFocus(
                      setting: _searched,
                      child:
                          _page(widget.section) ??
                          ShortcutsPane(shortcuts: widget.shortcuts),
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class SettingsDialog extends StatelessWidget {
  const SettingsDialog({super.key, required this.onClose, required this.child});

  final VoidCallback onClose;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return Stack(
      children: [
        Positioned.fill(
          child: GestureDetector(
            onTap: onClose,
            child: ColoredBox(color: Colors.black.withValues(alpha: 0.18)),
          ),
        ),
        Center(
          child: FloatingPanel(
            key: const Key('settings'),
            width: 1060,
            constraints: const BoxConstraints.tightFor(height: 640),
            child: Material(
              type: MaterialType.transparency,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  DialogHeader(
                    title: const Text('Settings'),
                    actions: const [],
                    onClose: onClose,
                  ),
                  Expanded(child: child),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class _SaveNotice extends StatelessWidget {
  const _SaveNotice({required this.text, required this.onDismiss});

  final String text;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      WsMetrics.space6,
      WsMetrics.space5,
      WsMetrics.space6,
      0,
    ),
    child: Row(
      children: [
        Expanded(child: WarningNotice(text, danger: true)),
        LiquidIconButton(
          icon: LucideIcons.x,
          tooltip: 'Close',
          onPressed: onDismiss,
        ),
      ],
    ),
  );
}
