typedef T3Tool = ({
  String action,
  String running,
  String done,
  String detail,
  String icon,
  int priority,
  String one,
  String many,
});

const _servers = {
  't3-code',
  't3_code',
  't3code',
  't3-code-direct',
  't3_code_direct',
};
final _separator = RegExp(r'__|[·.:/]|\s+');
final _completed = RegExp(r'\s+completed?$', caseSensitive: false);

final Map<String, T3Tool> _tools = {
  for (final line in _table.trim().split('\n'))
    if (line.split('|') case [
      final name,
      final action,
      final running,
      final done,
      final detail,
      final icon,
      final priority,
      ...final summary,
    ])
      name: (
        action: action,
        running: running,
        done: done,
        detail: detail,
        icon: icon,
        priority: int.parse(priority),
        one: summary.firstOrNull ?? _surface(icon, 'time'),
        many: summary.lastOrNull ?? _surface(icon, 'times'),
      ),
};

String _surface(String icon, String times) =>
    'Used ${icon == 'device' ? 'device controls' : 'browser'} # $times';

T3Tool? t3Tool(String? tool, String? act) {
  if (tool == null) return null;
  final bare = _bare(tool.trim().replaceFirst(_completed, ''));
  if (bare == null) return null;
  final named = switch ((bare, act)) {
    ('preview_act', final act?) => 'preview_$act',
    ('t3_queue', final act?) => 't3_queue_$act',
    ('t3_pending_request', final act?) => 't3_pending_request_$act',
    ('t3_thread_transfer', 'fork') => 't3_thread_fork',
    ('t3_thread_transfer', 'merge_back') => 't3_thread_merge_back',
    ('t3_thread_transfer', 'status') => 't3_thread_transfers',
    _ => bare,
  };
  return _tools[named] ?? _tools[bare];
}

String? _bare(String tool) {
  if (_tools.containsKey(tool)) return tool;
  final parts = [
    for (final part in tool.split(_separator))
      if (part.isNotEmpty) part,
  ];
  if (parts.firstOrNull == 'mcp') parts.removeAt(0);
  if (parts.length > 1 && _servers.contains(parts.first)) return parts.last;
  for (final server in _servers) {
    for (final joint in const ['-', '_']) {
      final prefix = '$server$joint';
      if (tool.startsWith(prefix)) {
        final rest = tool.substring(prefix.length);
        if (_tools.containsKey(rest)) return rest;
      }
    }
  }
  return null;
}

const _table = '''
link_pull_request|Link|Linking|Linked|a pull request|pull-request|1|Linked pull requests
link_pull_requests|Link|Linking|Linked|pull requests|pull-request|1|Linked pull requests
unlink_pull_request|Unlink|Unlinking|Unlinked|a pull request|pull-request|1|Unlinked pull requests
unlink_pull_requests|Unlink|Unlinking|Unlinked|pull requests by state|pull-request|1|Unlinked pull requests
list_thread_pull_requests|Check|Checking|Checked|linked pull requests|pull-request|1|Checked linked pull requests|Checked linked pull requests # times
watch_pull_request|Watch|Watching|Watching|a pull request|pull-request|1|Watching # pull request|Watching # pull requests
unwatch_pull_request|Stop watching|Unwatching|Stopped watching|a pull request|pull-request|1|Stopped watching # pull request|Stopped watching # pull requests
write_pull_request_guides|Write|Writing|Started writing|review guides|pull-request|1|Started writing review guides|Started writing review guides # times
read_pull_request_guide|Read|Reading|Read|a review guide|pull-request|1|Read # review guide|Read # review guides
list_issues|List|Listing|Listed|issues|t3-code|1|Listed issues # time|Listed issues # times
read_issue|Read|Reading|Read|an issue|t3-code|1|Read # issue|Read # issues
create_issue|File|Filing|Filed|an issue|t3-code|1|Filed # issue|Filed # issues
comment_on_issue|Comment on|Commenting on|Commented on|an issue|t3-code|1|Commented on # issue|Commented on # issues
set_issue_state|Change|Changing|Changed|an issue's state|t3-code|1|Changed the state of # issue|Changed the state of # issues
link_issue|Link|Linking|Linked|an issue|t3-code|1|Linked # issue|Linked # issues
unlink_issue|Unlink|Unlinking|Unlinked|an issue|t3-code|1|Unlinked # issue|Unlinked # issues
list_thread_issues|Check|Checking|Checked|linked issues|t3-code|1|Checked linked issues|Checked linked issues # times
pull_request_read|Read|Reading|Read|a pull request|pull-request|1|Read # pull request|Read # pull requests
pull_request_list|List|Listing|Listed|pull requests|pull-request|1|Listed pull requests # time|Listed pull requests # times
pull_request_create|Open|Opening|Opened|a pull request|pull-request|1|Opened # pull request|Opened # pull requests
pull_request_update|Update|Updating|Updated|a pull request|pull-request|1|Updated # pull request|Updated # pull requests
pull_request_respond|Respond|Responding|Responded|on a pull request|pull-request|1|Responded on pull requests # time|Responded on pull requests # times
pull_request_review|Review|Reviewing|Reviewed|a pull request|pull-request|1|Reviewed # pull request|Reviewed # pull requests
ci_logs|Read|Reading|Read|CI logs|pull-request|1|Read CI logs # time|Read CI logs # times
ci_rerun|Re-run|Re-running|Re-ran|CI|pull-request|1|Re-ran CI # time|Re-ran CI # times
pull_request_merge|Merge|Merging|Merged|a pull request|pull-request|1|Merged # pull request|Merged # pull requests
orchestrator_capabilities|Get|Getting|Got|orchestration capabilities|t3-code|1|Checked orchestration capabilities # time|Checked orchestration capabilities # times
delegate_task|Delegate|Delegating|Delegated|a child task|t3-code|0|Delegated # task|Delegated # tasks
task_status|Get|Getting|Got|delegated task status|t3-code|1|Checked task status # time|Checked task status # times
task_cancel|Cancel|Canceling|Requested cancellation of|a delegated task|t3-code|0|Requested cancellation of # task|Requested cancellation of # tasks
schedule_task|Schedule|Scheduling|Scheduled|a task|t3-code|0|Scheduled # task|Scheduled # tasks
list_scheduled_tasks|List|Listing|Listed|scheduled tasks|t3-code|1|Listed scheduled tasks # time|Listed scheduled tasks # times
update_scheduled_task|Update|Updating|Updated|a scheduled task|t3-code|0|Updated # scheduled task|Updated # scheduled tasks
delete_scheduled_task|Delete|Deleting|Requested deletion of|a scheduled task|t3-code|0|Requested deletion of # scheduled task|Requested deletion of # scheduled tasks
request_secret|Ask for|Asking for|Asked for|a secret|t3-code|1|Asked for # secret|Asked for # secrets
create_threads|Create|Creating|Created|T3 threads|t3-code|0|Requested thread creation # time|Requested thread creation # times
t3_thread_start|Start|Starting|Started|a T3 thread|t3-code|0|Requested thread creation # time|Requested thread creation # times
t3_thread_list|List|Listing|Listed|T3 threads|t3-code|1|Listed threads # time|Listed threads # times
t3_thread_read|Read|Reading|Read|a T3 thread|t3-code|1|Read threads # time|Read threads # times
t3_thread_send|Send|Sending|Sent|to a T3 thread|t3-code|0|Sent # message|Sent # messages
t3_thread_wait|Wait|Waiting|Waited|for a T3 thread|t3-code|1|Waited on threads # time|Waited on threads # times
t3_workflow_stop|Stop|Stopping|Requested a stop for|a workflow|t3-code|0|Requested stops for # workflow|Requested stops for # workflows
t3_background_wait|Update|Updating|Updated|background waits|t3-code|0|Updated background waits # time|Updated background waits # times
t3_thread_interrupt|Interrupt|Interrupting|Requested an interrupt of|a T3 thread|t3-code|0|Requested interrupts for # thread|Requested interrupts for # threads
t3_thread_force_stop|Interrupt|Interrupting|Requested an interrupt of|a T3 thread|t3-code|0|Requested interrupts for # thread|Requested interrupts for # threads
t3_worktree_handoff|Hand off|Handing off|Handed off|thread to a git worktree|t3-code|0|Handed off to # worktree|Handed off to # worktrees
t3_worktree_status|Get|Getting|Got|thread worktree status|t3-code|1|Checked worktree status # time|Checked worktree status # times
preview_status|Get|Getting|Got|preview browser status|browser|1
preview_open|Open|Opening|Opened|a page in the preview browser|browser|1
preview_navigate|Navigate|Navigating|Navigated|the preview browser|browser|1
preview_dialog|Respond|Responding|Responded|to a preview browser dialog|browser|1
preview_snapshot|Take a snapshot of|Taking a snapshot of|Took a snapshot of|the preview page|browser|1
preview_act|Use|Using|Used|the preview browser|browser|1
preview_click|Click|Clicking|Clicked|in the preview browser|browser|1
preview_press|Press|Pressing|Pressed|a key in the preview browser|browser|1
preview_type|Type|Typing|Typed|in the preview browser|browser|1
preview_hover|Hover|Hovering|Hovered|in the preview browser|browser|1
preview_select|Choose|Choosing|Chose|an option in the preview browser|browser|1
preview_drag|Drag|Dragging|Dragged|in the preview browser|browser|1
preview_upload|Upload|Uploading|Uploaded|files to the preview browser|browser|1
preview_scroll|Scroll|Scrolling|Scrolled|the preview browser|browser|1
preview_resize|Resize|Resizing|Resized|the preview browser|browser|1
preview_evaluate|Evaluate|Evaluating|Evaluated|script in the preview browser|browser|1
preview_wait_for|Wait|Waiting|Waited|for the preview page|browser|1
preview_set_appearance|Set|Setting|Set|preview browser appearance|browser|1
preview_recording_start|Start|Starting|Started|recording the preview browser|browser|1
preview_recording_stop|Stop|Stopping|Stopped|recording the preview browser|browser|1
device_list|List|Listing|Listed|simulators and emulators|device|1
device_open|Open|Opening|Opened|a device in the Device panel|device|1
device_screenshot|Take a screenshot of|Taking a screenshot of|Took a screenshot of|the device|device|1
device_close|Close|Closing|Closed|a device|device|1
run_scheduled_task_now|Run|Running|Requested a run of|a scheduled task|t3-code|0|Requested # scheduled task run|Requested # scheduled task runs
t3_queue|Manage|Managing|Managed|queued messages|t3-code|0|Edited # queued message|Edited # queued messages
t3_pending_request|Handle|Handling|Handled|pending questions|t3-code|0|Answered # pending question request|Answered # pending question requests
t3_workflow|Use|Using|Used|workflow runs|t3-code|0|Sent # message|Sent # messages
t3_submit_output|Submit|Submitting|Submitted|the result|t3-code|0|Sent # message|Sent # messages
t3_queue_list|List|Listing|Listed|queued messages|t3-code|1|Listed queued messages # time|Listed queued messages # times
t3_queue_read|Read|Reading|Read|a queued message|t3-code|1|Read # queued message|Read # queued messages
t3_queue_edit|Edit|Editing|Edited|a queued message|t3-code|0|Edited # queued message|Edited # queued messages
t3_queue_cancel|Cancel|Canceling|Requested cancellation of|a queued run|t3-code|0|Requested cancellation of # queued run|Requested cancellation of # queued runs
t3_queue_reorder|Reorder|Reordering|Reordered|a queued run|t3-code|0|Reordered # queued run|Reordered # queued runs
t3_queue_promote_to_steer|Steer with|Steering with|Requested steering with|a queued message|t3-code|0|Requested steering with # queued message|Requested steering with # queued messages
t3_pending_request_list|List|Listing|Listed|pending questions|t3-code|1|Listed pending questions # time|Listed pending questions # times
t3_pending_request_read|Read|Reading|Read|pending questions|t3-code|1|Read # pending question request|Read # pending question requests
t3_pending_request_respond|Answer|Answering|Answered|pending questions|t3-code|0|Answered # pending question request|Answered # pending question requests
t3_thread_configuration|Read|Reading|Read|thread configuration|t3-code|1|Checked thread configuration # time|Checked thread configuration # times
t3_thread_configure|Use|Using|Used|thread model settings|t3-code|0|Set thread model # time|Set thread model # times
t3_thread_transfer|Use|Using|Used|thread transfers|t3-code|0|Requested # thread fork|Requested # thread forks
t3_thread_fork|Fork|Forking|Requested a fork of|this thread|t3-code|0|Requested # thread fork|Requested # thread forks
t3_thread_merge_back|Merge|Merging|Requested a merge of|thread context|t3-code|0|Requested # context merge|Requested # context merges
t3_thread_search|Search|Searching|Searched|thread content|t3-code|1|Searched threads # time|Searched threads # times
t3_thread_transfers|Read|Reading|Read|thread transfers|t3-code|1|Checked thread transfers # time|Checked thread transfers # times
t3_thread_organize|Organize|Organizing|Organized|a thread|t3-code|0|Organized threads # time|Organized threads # times
t3_thread_group|Organize|Organizing|Organized|a thread|t3-code|0|Organized threads # time|Organized threads # times
t3_thread_update|Update|Updating|Updated|T3 thread metadata|t3-code|0|Updated # thread|Updated # threads
t3_worktree_list|List|Listing|Listed|workspace branches|t3-code|1|Listed workspace branches # time|Listed workspace branches # times
t3_preview_list|List|Listing|Listed|preview tabs|browser|1
t3_preview_close|Close|Closing|Closed|a preview tab|browser|1
t3_environment_read|Read|Reading|Read|environment preferences|t3-code|1|Checked environment preferences # time|Checked environment preferences # times
t3_thread_handoff|Ask|Asking|Asked|to move this thread to another environment|t3-code|0|Updated # thread|Updated # threads
t3_environment_links|List|Listing|Listed|linked environments|t3-code|1|Listed linked environments # time|Listed linked environments # times
t3_environment_link|Ask to link|Asking to link|Asked to link|an environment|t3-code|1|Asked to link # environment|Asked to link # environments
t3_environment_unlink|Forget|Forgetting|Forgot|a linked environment|t3-code|1|Forgot # linked environment|Forgot # linked environments
t3_environment_preferences_update|Update|Updating|Updated|environment preferences|t3-code|0|Updated environment preferences # time|Updated environment preferences # times
t3_theme_read|Read|Reading|Read|themes|t3-code|1|Checked themes # time|Checked themes # times
t3_theme_set|Set|Setting|Set|the theme|t3-code|0|Set the theme # time|Set the theme # times
t3_widget_set|Set|Setting|Set|a Home Screen widget|t3-code|0|Set a Home Screen widget # time|Set Home Screen widgets # times
t3_widget_list|List|Listing|Listed|Home Screen widgets|t3-code|1|Listed Home Screen widgets # time|Listed Home Screen widgets # times
t3_widget_delete|Delete|Deleting|Deleted|a Home Screen widget|t3-code|0|Deleted a Home Screen widget # time|Deleted Home Screen widgets # times
t3_mcp_servers_read|List|Listing|Listed|MCP servers|t3-code|1|Checked MCP servers # time|Checked MCP servers # times
t3_mcp_server_update|Set up|Setting up|Set up|an MCP server|t3-code|0|Set up # MCP server|Set up # MCP servers
t3_thread_launch|Launch|Launching|Launched|a project thread|t3-code|0|Requested thread creation # time|Requested thread creation # times
t3_thread_import|Import|Importing|Imported|a thread from another environment|t3-code|0|Requested thread creation # time|Requested thread creation # times
t3_project_list|List|Listing|Listed|projects|t3-code|1|Listed projects # time|Listed projects # times
t3_project_read|Read|Reading|Read|a project|t3-code|1|Read # project|Read # projects
t3_project_create|Register|Registering|Registered|a project|t3-code|0|Registered # project|Registered # projects
t3_project_update|Update|Updating|Updated|a project|t3-code|0|Updated # project|Updated # projects
t3_project_delete|Delete|Deleting|Deleted|a project|t3-code|0|Deleted # project|Deleted # projects
t3_project_clone|Clone|Cloning|Cloned|a repository|t3-code|0|Cloned # repository|Cloned # repositories
t3_attachment_prepare_upload|Prepare|Preparing|Prepared|an attachment upload|t3-code|0|Prepared # attachment upload|Prepared # attachment uploads
t3_attachment_discard|Discard|Discarding|Discarded|a pending attachment|t3-code|0|Discarded # pending attachment|Discarded # pending attachments
t3_thread_send_attachments|Send|Sending|Sent|attachments|t3-code|0|Sent attachments # time|Sent attachments # times
html_preview|Preview|Previewing|Previewed|an HTML page|t3-code|1|Previewed # HTML page|Previewed # HTML pages
html_render|Render|Rendering|Rendered|an HTML page|t3-code|1|Rendered # HTML page|Rendered # HTML pages
send_to_user|Send|Sending|Sent|a message|t3-code|1|Sent # message|Sent # messages
t3_feedback|Write|Writing|Wrote|T3 feedback|t3-code|1|Wrote # T3 feedback report|Wrote # T3 feedback reports
tool_search|Search|Searching|Searched|T3 tools|t3-code|2|Searched T3 tools # time|Searched T3 tools # times
''';
