import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'src/agent/layout_settings.dart';
import 'src/agent/usage_preferences.dart';
import 'src/whiteboard/board_controller.dart';
import 'src/workspace/device_views.dart';
import 'src/workspace/render/render_app.dart';
import 'src/workspace/workspaces.dart';
import 'src/workspace/web/web_embeds.dart';
import 'src/agent_hosts/agent_hosts.dart';
import 'src/app.dart';
import 'src/browser/linux_pages.dart';
import 'src/app_locale.dart' show systemFormats;
import 'src/appearance.dart';
import 'src/diff/diff_settings.dart';
import 'src/agent/chat_settings.dart';
import 'src/agent/session_card_settings.dart';
import 'src/launch.dart';
import 'src/links/incoming_links.dart';
import 'src/notifications/notification_settings.dart';
import 'src/notifications/system_notifications.dart';
import 'src/overlay_semantics.dart';
import 'src/session/git_hosts.dart';
import 'src/session/private_text.dart';
import 'src/session/projects.dart';
import 'src/session/sidebar_settings.dart';
import 'src/rust/api/private_text.dart';
import 'src/rust/frb_generated.dart';
import 'src/print_files.dart';
import 'src/settings_file.dart';
import 'src/shortcuts/shortcut_store.dart';
import 'src/theme/glass.dart';

Future<bool> loadNative(Appearance chosen, Future<void> Function() init) async {
  try {
    await init();
    return true;
  } on Object catch (error) {
    stderr.writeln('Liquid could not start: $error');
    final reason = error is String && !error.contains(RegExp(r'[/\\]'))
        ? error
        : 'The native library could not be loaded.';
    runApp(OpeningLiquid(chosen, problem: 'Liquid could not start: $reason'));
    return false;
  }
}

Future<void> _init() async {
  final stem = RustLib.kDefaultExternalLibraryLoaderConfig.stem;
  await RustLib.init(
    externalLibrary: .open(
      Platform.isMacOS
          ? '@executable_path/../Frameworks/$stem.framework/$stem'
          : 'lib$stem.so',
    ),
  );
}

Future<void> main(List<String> args) async {
  if (Platform.isLinux) systemFormats = Platform.environment;
  if (args.contains(renderFlag)) return renderApp();
  LiquidBinding();
  if (Platform.isLinux) {
    ServicesBinding.instance.defaultBinaryMessenger.setMessageHandler(
      'liquid/key',
      (data) async => data,
    );
    LinuxPages.install();
  }
  final settings = settingsDirectory(
    Platform.environment,
    defaultTargetPlatform,
  );
  final unread = SavedSettings<void>(null, null, 'the settings');
  SettingsFile kept(String name) =>
      SettingsFile(File('$settings/$name.json'), unread.problem);
  final appearance = await AppearanceController.load(kept('appearance'));
  if (Platform.isMacOS) await watchAccessibility();
  runApp(OpeningLiquid(appearance.value));
  if (!await loadNative(appearance.value, _init)) return;
  if (Platform.isMacOS || Platform.isLinux) {
    final data = dataDirectory(Platform.environment, defaultTargetPlatform);
    final local = PrintFiles(Directory('$data/temporary-print'));
    final files = PrintFiles.current = Platform.isLinux
        ? PrintFiles.linux(Platform.environment['HOME']!)
        : local;
    try {
      await files.clear();
      if (Platform.isLinux) await local.clear();
    } on FileSystemException {
      stderr.writeln('Liquid could not remove old print copies.');
    }
  }
  unawaited(deleteSettings(settings, 'browser_history'));
  final agentHostsFile = kept('agent_hosts');
  final agentHosts = await AgentHostsSettings.load(agentHostsFile);
  final projects = await ProjectList.load(
    kept('projects'),
    first: launchProject(Platform.environment),
  );
  final chatSettings = await ChatSettingsController.load(kept('chat'));
  final gitHosts = await GitHosts.load(kept('git_hosts'));
  final sidebar = await SidebarSettingsController.load(kept('sidebar'));
  final notifications = await NotificationSettingsController.load(
    kept('notifications'),
    ChannelNotifications(),
  );
  final privateText = PrivateText(
    () => LiquidPrivateText.open(
      dir: '$settings/private-text',
      startEmpty: false,
    ),
    startEmpty: () =>
        LiquidPrivateText.open(dir: '$settings/private-text', startEmpty: true),
    plainComments: File('$settings/pull_request_drafts.json'),
  );
  final launch = launchFromEnvironment(
    Platform.environment,
    startAddress: agentHosts.activeAddress,
    projects: projects,
    chatSettings: chatSettings,
    gitHosts: gitHosts,
    sidebar: sidebar,
    privateText: privateText,
  );
  if (launch.problem case final problem?) stderr.writeln('Liquid: $problem');
  final links = RustAgentHostLinks(launch.state, Platform.environment);
  unawaited(links.connect(null));
  for (final host in agentHosts.hosts) {
    unawaited(links.connect(host.address));
  }
  Timer? news;
  const MethodChannel('liquid/network').setMethodCallHandler((_) async {
    news ??= Timer(const Duration(seconds: 1), () {
      news = null;
      links.networkChanged();
      WebEmbeds.networkChanged();
    });
  });
  followIncomingLinks().ignore();
  unawaited(privateText.load());
  final workspaces = await Workspaces.load(
    dataDirectory(Platform.environment, defaultTargetPlatform),
    (dir, create) => openWorkspace(dir, show: false, create: create),
    file: kept('workspaces'),
    drafts: privateText.pageDrafts,
  );
  AppLifecycleListener(
    onResume: () {
      links.retryAll();
      workspaces.current?.checkDue();
    },
  );
  Future<SavedSettings<Map<String, Object?>>> savedMap(
    String name,
    String what,
  ) async {
    final file = kept(name);
    return SavedSettings(await file.load() ?? const {}, file.save, what);
  }

  final inks = await savedMap('whiteboard', 'the Whiteboard colors');
  boardTools
    ..restore(inks.value)
    ..saveTo = inks.change;
  final issueViewsSaved = await savedMap(
    'issue_views',
    'the saved issue views',
  );
  issueViews
    ..restore(issueViewsSaved.value)
    ..saveTo = issueViewsSaved.change;
  final pullRequestViewsSaved = await savedMap(
    'pull_request_views',
    'the saved pull request views',
  );
  pullRequestViews
    ..restore(pullRequestViewsSaved.value)
    ..saveTo = pullRequestViewsSaved.change;
  final usageSaved = await savedMap('usage', 'the Usage page choices');
  usagePreferences
    ..restore(usageSaved.value)
    ..saveTo = usageSaved.change;
  final surface = ValueNotifier(launch);
  late final AgentHostsController hosts;
  hosts = AgentHostsController(
    settings: agentHosts,
    bridge: RustAgentHostBridge(
      home: Platform.environment['META_HARNESS_HOME'],
    ),
    save: AgentHostsSettings.savedIn(agentHostsFile, agentHosts),
    links: links,
    workspaces: () => followable(workspaces, hosts.value.areas),
  );
  launch.state.hostPins.follow(hosts);
  runApp(
    LiquidApp(
      launch: surface,
      workspaces: workspaces,
      shortcuts: await ShortcutController.load(
        ShortcutStore(kept('shortcuts')),
      ),
      chatSettings: chatSettings,
      notifications: notifications,
      diffSettings: await DiffSettingsController.load(kept('diff')),
      cardSettings: await SessionCardSettingsController.load(
        kept('session_card'),
      ),
      layout: await LayoutSettingsController.load(kept('layout')),
      appearance: appearance,
      otherSettings: [
        unread,
        inks,
        issueViewsSaved,
        pullRequestViewsSaved,
        usageSaved,
        ...privateText.settings,
        gitHosts,
        sidebar,
      ],
      agentHosts: hosts,
    ),
  );
  WidgetsBinding.instance.addPostFrameCallback(
    (_) => unawaited(workspaces.recover()),
  );
}
