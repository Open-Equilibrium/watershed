import 'package:flutter/material.dart';

import '../rust/api/source.dart';
import '../theme/icons.dart';

String fileSize(int bytes) => switch (bytes) {
  < 1024 => '$bytes B',
  < 1024 * 1024 => '${(bytes / 1024).round()} KB',
  _ => '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB',
};

String kindOf(String name) {
  final dot = name.lastIndexOf('.');
  return switch (dot < 0 ? '' : name.substring(dot + 1).toLowerCase()) {
    'csv' => 'CSV',
    'tsv' => 'TSV',
    'md' || 'markdown' => 'Markdown',
    'txt' => 'Text',
    'pdf' => 'PDF',
    'png' || 'jpg' || 'jpeg' || 'gif' || 'webp' || 'heic' => 'Image',
    _ => 'File',
  };
}

bool tabular(BridgeSource source) =>
    source.kind == BridgeSourceKind.file &&
    const {'CSV', 'TSV'}.contains(kindOf(source.name));

IconData sourceIcon(String name, {required bool folder}) {
  if (folder) return LucideIcons.folder;
  return switch (kindOf(name)) {
    'CSV' || 'TSV' => LucideIcons.fileSpreadsheet,
    'Image' => LucideIcons.image,
    'Markdown' || 'Text' => LucideIcons.fileText,
    _ => LucideIcons.file,
  };
}

String sourceListName(BridgeSourceList list) => switch (list) {
  BridgeSourceList.pullRequests => 'Pull requests',
  BridgeSourceList.issues => 'Issues',
  BridgeSourceList.branches => 'Branches',
};

IconData sourceListIcon(BridgeSourceList list) => switch (list) {
  BridgeSourceList.pullRequests => LucideIcons.gitPullRequest,
  BridgeSourceList.issues => LucideIcons.circleDot,
  BridgeSourceList.branches => LucideIcons.gitBranch,
};
