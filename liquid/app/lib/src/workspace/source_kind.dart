import 'package:flutter/material.dart';

import '../rust/api/source.dart';
import '../theme/icons.dart';

const sourceDeletedForGood = 'This Source was deleted for good';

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
    source.kind == .file && const {'CSV', 'TSV'}.contains(kindOf(source.name));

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
  .pullRequests => 'Pull requests',
  .issues => 'Issues',
  .branches => 'Branches',
};

IconData sourceListIcon(BridgeSourceList list) => switch (list) {
  .pullRequests => LucideIcons.gitPullRequest,
  .issues => LucideIcons.circleDot,
  .branches => LucideIcons.gitBranch,
};
