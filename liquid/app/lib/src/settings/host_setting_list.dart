import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/host_settings.dart';
import '../session/backend.dart';
import 'host_settings_pane.dart';
import 'setting_list.dart';

typedef HostSettingGroup =
    SettingGroup<BridgeHostSettings, BridgeHostSettingsPatch>;

typedef HostSetting = Setting<BridgeHostSettings, BridgeHostSettingsPatch>;

final hostSettingDefaults = defaultHostSettings();

class const HostSettingList({
  super.key,
  required super.host,
  required final String name,
  required final List<HostSettingGroup> groups,
  final VoidCallback? onSaved,
}) extends HostPane {
  @override
  State<HostSettingList> createState() => _HostSettingListState();
}

class _HostSettingListState() extends HostPaneState<HostSettingList> {
  late final _settings = hold(
    widget.name,
    () => widget.host.hostSettings(),
    quiet: true,
  );

  Future<void> _save(
    BridgeHostSettings current,
    BridgeHostSettingsPatch patch,
  ) async {
    final saved = await _settings.change(
      patchedHostSettings(settings: current, patch: patch),
      () => queue((host) => host.updateHostSettings(patch)),
    );
    if (saved) widget.onSaved?.call();
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    children: _settings.rows(
      (current) => [
        widget.groups.column(
          current,
          hostSettingDefaults,
          (patch) => unawaited(_save(current, patch)),
        ),
      ],
    ),
  );
}

class const HostSettingsPane({
  super.key,
  required final HostBackend host,
  required final String title,
  required final List<HostSettingGroup> groups,
  final VoidCallback? onSaved,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SettingsPane(
    title: title,
    children: [
      HostSettingList(
        host: host,
        name: '$title settings',
        groups: groups,
        onSaved: onSaved,
      ),
    ],
  );
}
