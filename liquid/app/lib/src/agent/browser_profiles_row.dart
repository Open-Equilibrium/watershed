import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_history.dart';
import '../browser/browser_profiles.dart';
import '../controls.dart';
import '../menu.dart';
import '../session/session_state.dart' show NoticeLevel;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../settings/host_settings_pane.dart';
import 'chat_settings.dart';

const browserProfilesText = SettingText(
  'Browser profiles',
  'Profiles separate cookies and logins. Incognito data is cleared when the app closes.',
);

class const BrowserProfilesRow({
  super.key,
  required final ChatSettingsController settings,
  required final void Function(NoticeLevel level, String text) tell,
}) extends StatelessWidget {
  Future<void> _clear(BuildContext context, BrowserProfile profile) async {
    final BrowserProfile(:id, :name) = profile;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: 'Clear “$name”’s cookies and cache?',
        action: 'Clear data',
        children: [
          Text(
            'You are signed out of its sites.',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    );
    if (confirmed != true) return;
    try {
      await BrowserProfileData.clear(id);
      tell(.info, 'Cleared $name’s cookies and cache');
    } on PlatformException {
      tell(.error, 'Could not clear $name’s data');
    }
  }

  void _plain(BuildContext context, BrowserProfile profile) => unawaited(
    showDialog<void>(
      context: context,
      builder: (context) => _PlainDialog(settings, profile),
    ),
  );

  void _remove(BuildContext context, BrowserProfile profile) => unawaited(
    showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (context) => _RemoveDialog(settings, profile),
    ),
  );

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: BrowserProfiles.supported,
    builder: (context, supported, _) {
      final profiles = settings.value.browser.profiles;
      return SettingRow.text(
        browserProfilesText,
        control: SecondaryButton(
          label: 'Add profile',
          icon: LucideIcons.plus,
          disabledReason: !supported
              ? browserProfilesNeed
              : 'You’ve reached the profile limit',
          onPressed: supported && !profiles.full
              ? () => settings.changeBrowserProfiles(
                  (profiles) => profiles.withNew(),
                )
              : null,
        ),
        below: supported
            ? _list(context, profiles)
            : Text(browserProfilesNeed, style: compactStyle(context.ws.text)),
      );
    },
  );

  Widget _list(BuildContext context, BrowserProfiles profiles) {
    final ws = context.ws;
    return Container(
      decoration: roundedBox(null, border: ws.border),
      child: Column(
        children: [
          for (final (index, profile) in profiles.kept.indexed)
            Container(
              padding: const .symmetric(
                horizontal: WsMetrics.space4,
                vertical: WsMetrics.space2,
              ),
              decoration: index == 0
                  ? null
                  : BoxDecoration(
                      border: Border(top: BorderSide(color: ws.border)),
                    ),
              child: _profile(context, profiles, profile),
            ),
        ],
      ),
    );
  }

  Widget _profile(
    BuildContext context,
    BrowserProfiles profiles,
    BrowserProfile profile,
  ) {
    final ws = context.ws;
    final BrowserProfile(:id, :name) = profile;
    final own = id != BrowserProfile.standard.id;
    final starts = id == profiles.start;
    return Row(
      key: ValueKey(id),
      spacing: WsMetrics.space3,
      children: [
        Expanded(
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              if (own)
                Flexible(
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 224),
                    child: Semantics(
                      label: 'Rename $name',
                      child: CommitTextField(
                        value: name,
                        validate: (text) =>
                            text.isEmpty ? 'Enter a name.' : null,
                        onCommit: (text) => settings.changeBrowserProfiles(
                          (profiles) => profiles.renamed(id, text),
                        ),
                      ),
                    ),
                  ),
                )
              else
                Text(name, style: uiStyle(ws.text)),
              if (starts)
                Container(
                  padding: const .symmetric(horizontal: WsMetrics.space2),
                  decoration: roundedBox(null, border: ws.borderStrong),
                  child: Text('Default', style: smallStyle(ws.textMuted)),
                ),
            ],
          ),
        ),
        MenuButton<VoidCallback>(
          icon: LucideIcons.ellipsisVertical,
          tooltip: '$name options',
          end: true,
          width: 224,
          onSelected: (run) => run(),
          entries: (choose) => [
            MenuRow(
              label: 'Set as default',
              disabledReason: 'New pages already open in it',
              onTap: starts
                  ? null
                  : () => choose(
                      () => settings.changeBrowserProfiles(
                        (profiles) => profiles.startingWith(id),
                      ),
                    ),
            ),
            MenuRow(
              label: 'Unencrypted websites',
              disabledReason: 'No website in this profile loads unencrypted',
              onTap: profiles.plainOf(id).isEmpty
                  ? null
                  : () => choose(() => _plain(context, profile)),
            ),
            MenuRow(
              label: 'Clear cookies and cache',
              onTap: () => choose(() => unawaited(_clear(context, profile))),
            ),
            if (own)
              MenuRow(
                label: 'Remove profile and data',
                danger: true,
                onTap: () => choose(() => _remove(context, profile)),
              ),
          ],
        ),
      ],
    );
  }
}

class const _PlainDialog(
  final ChatSettingsController settings,
  final BrowserProfile profile,
) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: settings,
    builder: (context, _) {
      final ws = context.ws;
      final BrowserProfile(:id, :name) = profile;
      return ActionDialog(
        title: 'Unencrypted websites in “$name”',
        actions: const [],
        children: [
          Text(
            'These load without encryption. Liquid asks again for one you '
            'remove.',
            style: DangerDialog.text(context),
          ),
          Column(
            children: [
              for (final host in settings.value.browser.profiles.plainOf(id))
                Container(
                  key: ValueKey(host),
                  constraints: const BoxConstraints(
                    minHeight: WsMetrics.rowTable,
                  ),
                  decoration: BoxDecoration(
                    border: Border(top: BorderSide(color: ws.border)),
                  ),
                  child: Row(
                    children: [
                      Expanded(child: Text(host, style: uiStyle(ws.text))),
                      LiquidIconButton(
                        icon: LucideIcons.x,
                        tooltip: 'Remove $host',
                        onPressed: () => settings.changeBrowserProfiles(
                          (profiles) => profiles.withoutPlain(id, host),
                        ),
                      ),
                    ],
                  ),
                ),
            ],
          ),
        ],
      );
    },
  );
}

class const _RemoveDialog(
  final ChatSettingsController settings,
  final BrowserProfile profile,
) extends StatefulWidget {
  @override
  State<_RemoveDialog> createState() => _RemoveDialogState();
}

class _RemoveDialogState() extends State<_RemoveDialog> {
  var _removing = false;
  var _failed = false;

  Future<void> _remove() async {
    final id = widget.profile.id;
    final settings = widget.settings;
    setState(() {
      _removing = true;
      _failed = false;
    });
    try {
      await BrowserProfileData.clear(id);
    } on PlatformException {
      if (!mounted) return;
      setState(() {
        _removing = false;
        _failed = true;
      });
      return;
    }
    settings.changeBrowserProfiles((profiles) => profiles.without(id));
    browserHistories.forget(id);
    if (mounted) Navigator.of(context).pop();
    await BrowserProfileData.delete(id);
  }

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: 'Remove “${widget.profile.name}”?',
    dismissible: !_removing,
    dismissReason: 'The profile is being removed',
    actions: [
      DangerButton(
        label: _removing ? 'Removing…' : 'Remove profile',
        onPressed: _removing ? null : () => unawaited(_remove()),
        disabledReason: 'The profile is being removed',
      ),
    ],
    children: [
      Text(
        'Its cookies, logins and recent pages are deleted. Tabs already open in this '
        'profile stay open until you close them.',
        style: DangerDialog.text(context),
      ),
      if (_failed)
        Semantics(
          liveRegion: true,
          child: Text(
            'Profile data could not be deleted. Try again.',
            style: compactStyle(context.ws.danger),
          ),
        ),
    ],
  );
}
