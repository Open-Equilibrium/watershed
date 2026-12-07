import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'agent/session_card_settings.dart';
import 'appearance.dart';
import 'settings/client_pages.dart';
import 'settings/host_pages.dart';
import 'settings/host_settings_pane.dart';
import 'settings/projects_pane.dart';
import 'settings/providers_pane.dart';
import 'settings/source_control_pane.dart';
import 'settings/worktrees_pane.dart';
import 'controls.dart';
import 'settings_file.dart';
import 'shortcuts/keymap.dart';
import 'shortcuts/shortcut_store.dart';
import 'shortcuts/shortcuts_page.dart';
import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';
import 'workspace/automations.dart' show DialogHeader;

/// The settings pages. [label] is the name the sidebar and the search show.
enum SettingsSection {
  general('General'),
  appearance('Appearance'),
  chat('Chat'),
  diffs('Diffs & pull requests'),
  shortcuts('Shortcuts'),
  providers('Providers'),
  threads('Threads'),
  roles('Roles'),
  projects('Projects'),
  sourceControl('Source control & issues'),
  worktrees('Worktrees'),
  agentHosts('Agent hosts'),
  archive('Archive');

  const SettingsSection(this.label);

  final String label;
}

/// The sidebar groups in T3 Code's order. Each Liquid page sits in the group of T3 Code's page it
/// corresponds to.
const _groups = [
  (
    'Preferences',
    [
      SettingsSection.general,
      SettingsSection.appearance,
      SettingsSection.chat,
      SettingsSection.diffs,
      SettingsSection.shortcuts,
    ],
  ),
  (
    'Agents',
    [SettingsSection.providers, SettingsSection.threads, SettingsSection.roles],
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
  ('More', [SettingsSection.archive]),
];

/// The settings the search finds by their T3 Code title or description, by page.
const _settingTexts = {
  SettingsSection.providers: providersTexts,
  SettingsSection.threads: threadsTexts,
  SettingsSection.sourceControl: sourceControlTexts,
  SettingsSection.chat: chatTexts,
  SettingsSection.diffs: diffsTexts,
  SettingsSection.worktrees: worktreesTexts,
  SettingsSection.projects: projectsTexts,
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
    this.archive,
    this.roles,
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
  final Widget? archive;
  final Widget? roles;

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

  /// The page for [section], or null where this Liquid has none to show.
  Widget? _page(SettingsSection section) => switch (section) {
    SettingsSection.general => widget.general,
    SettingsSection.appearance => switch (widget.appearance) {
      final appearance? => AppearancePane(
        appearance: appearance,
        cardSettings: widget.cardSettings,
      ),
      null => null,
    },
    SettingsSection.shortcuts => ShortcutsPane(shortcuts: widget.shortcuts),
    SettingsSection.providers => widget.providers,
    SettingsSection.threads => widget.threads,
    SettingsSection.roles => widget.roles,
    SettingsSection.chat => widget.chat,
    SettingsSection.diffs => widget.diffs,
    SettingsSection.sourceControl => widget.sourceControl,
    SettingsSection.worktrees => widget.worktrees,
    SettingsSection.projects => widget.projects,
    SettingsSection.agentHosts => widget.agentHosts,
    SettingsSection.archive => widget.archive,
  };

  /// The pages and settings whose title or description holds the search text, pages first.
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

  /// Opens [section]; a [setting] the search found is shown in its page, with its fold open.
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
          onTap: () => _open(section),
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          child: Ink(
            height: WsMetrics.rowNav,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
            decoration: BoxDecoration(
              color: widget.section == section ? ws.selected : null,
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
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
              width: 150,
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
    final ws = context.ws;
    return Stack(
      children: [
        Positioned.fill(
          child: GestureDetector(
            onTap: onClose,
            child: ColoredBox(color: Colors.black.withValues(alpha: 0.18)),
          ),
        ),
        Center(
          child: Container(
            key: const Key('settings'),
            width: 1060,
            height: 640,
            decoration: BoxDecoration(
              color: ws.surface,
              borderRadius: BorderRadius.circular(WsMetrics.radiusXl),
              boxShadow: ws.shadow,
            ),
            clipBehavior: Clip.antiAlias,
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
