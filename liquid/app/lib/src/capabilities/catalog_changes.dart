import '../rust/api/capability_sets.dart';
import '../rust/third_party/liquid_core.dart';
import 'area_state.dart';

extension CatalogChanges on CapabilitiesState {
  Future<void> newSet(String name) =>
      made(() => api.capabilitiesNewSet(name: name), 'capability set');

  Future<void> renameSet(BridgeCapabilitySet set, String name) => change(
    () => api.capabilitiesRenameSet(setId: set.id, name: name),
    'rename this capability set',
  );

  Future<void> deleteSet(BridgeCapabilitySet set) =>
      remove(set.id, () => api.capabilitiesDeleteSet(setId: set.id));

  Future<void> switchInSet(BridgeCapabilitySet set, String item, bool on) =>
      change(
        () =>
            api.capabilitiesSwitchInSet(setId: set.id, item: item, enabled: on),
        'change ${set.name}',
      );

  Future<void> chooseTools(BridgeCapabilitySet set, BridgeToolChoice choice) =>
      change(
        () => api.capabilitiesSetTools(setId: set.id, choice: choice),
        'change ${set.name}',
      );

  Future<void> setDefaultSet(BridgeCapabilitySet? set) => change(
    () => api.capabilitiesSetDefaultSet(setId: set?.id),
    'change the default for new threads',
  );

  Future<void> newCli(String name, String command, String description) => made(
    () => api.capabilitiesNewCli(
      name: name,
      command: command,
      description: description,
    ),
    'CLI',
  );

  Future<void> editCli(
    BridgeCliEntry cli,
    String name,
    String command,
    String description,
  ) => change(
    () => api.capabilitiesEditCli(
      cli: cli.id,
      name: name,
      command: command,
      description: description,
    ),
    'save this CLI',
  );

  Future<void> deleteCli(BridgeCliEntry cli) =>
      remove(cli.id, () => api.capabilitiesDeleteCli(cli: cli.id));

  Future<String?> newFolder(FolderKind kind, String name) =>
      create(() => api.capabilitiesNewFolder(kind: kind, name: name), 'folder');

  Future<void> renameFolder(CapabilityFolder folder, String name) => change(
    () => api.capabilitiesRenameFolder(folder: folder.id, name: name),
    'rename this folder',
  );

  Future<void> deleteFolder(CapabilityFolder folder) => change(
    () => api.capabilitiesDeleteFolder(folder: folder.id),
    'delete this folder',
  );

  Future<void> moveToFolder(String item, FolderKind kind, String? folder) =>
      change(
        () => api.capabilitiesMoveToFolder(
          item: item,
          kind: kind,
          folder: folder,
        ),
        'move this',
      );
}
