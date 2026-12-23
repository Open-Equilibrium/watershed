mod agent;
mod agent_grant;
mod app;
mod app_check;
pub use app_check::MAX_CHECK_SESSIONS;
mod app_cli;
mod app_draft;
mod app_run;
mod app_tables;
mod assign;
mod attachment;
mod automation;
mod broken_reference;
mod calculation;
mod capability;
mod capability_edit;
mod capability_folder;
mod capability_named;
mod capability_rules;
mod capability_sent;
mod capability_set;
mod capability_taken;
mod capability_text;
mod capability_title;
mod capability_tools;
mod capability_transfer;
mod cell_writer;
mod chart;
mod cli;
mod cli_page;
mod cli_search;
mod cli_table;
mod cli_view;
mod clipboard_cells;
mod clock;
#[cfg(feature = "test-clock")]
pub use clock::passed;
mod connection;
mod conversation;
mod copies;
mod database;
mod database_query;
mod drawing;
mod entry_map;
mod formula;
mod found_field;
mod found_kind;
mod grouping;
mod history;
mod id;
mod inverse;
mod inverse_read;
mod inverse_sequence;
mod joined;
mod joined_query;
mod link_index;
mod liquid_template;
mod markdown;
mod markdown_growing;
mod mcp_value;
mod model;
mod mutation;
mod numbering;
mod order;
mod paste_fit;
mod paste_questions;
mod pasted_table;
mod patch;
mod private_text;
mod proposal;
mod purge;
mod references;
mod repository_link;
mod review;
mod revision;
mod revision_changes;
mod revision_restore;
mod revision_undo;
mod role;
mod root_map;
mod row_json;
mod row_page;
mod search;
mod section;
mod section_value;
mod shown_id;
mod skill_file;
mod skipped_step;
mod sort_key;
mod source;
mod source_file;
mod source_repository;
mod source_tab;
mod start;
mod step_condition;
mod store;
mod tab;
mod table_change;
mod table_fill;
mod table_paste;
mod table_range;
mod template;
mod template_automation;
mod template_file;
mod template_preview;
mod template_read;
mod template_write;
mod text_diff;
mod tidy;
mod total;
mod typed_text;
mod values;
mod workspace;
mod workspace_commit;
pub use agent::{LIQUID_AI, OTHER_AGENTS, sensitive_kind};
pub use agent_grant::{AgentGrant, GrantState, MAX_AGENT_GRANTS};
pub use liquid_template::TemplateEntry;
pub use template_automation::{Missing, Stays};
pub use template_preview::{
    PreviewTable, PreviewView, TemplateChoice, TemplateChoices, TemplatePreview,
};
pub use workspace_commit::MAX_PAGE_BYTES;
mod workspace_index;
mod workspace_joined;
mod workspace_joining;
mod workspace_linked;
mod workspace_markdown;
mod workspace_page;
mod workspace_page_tree;
mod workspace_read;
mod workspace_section;
mod workspace_table;
mod workspace_template;
mod workspace_view;
mod workspace_write;

pub use app::{
    AppAction, AppBlock, AppCall, AppConnection, AppEntry, AppRuntime, AppSummary, MAX_APP_BYTES,
    read_set_touched,
};
pub use app_draft::{
    AppDraft, AppVersion, ChangeKind, DraftChange, MAX_SUMMARY_BYTES, actor_label,
};
pub use app_run::{APP_PAGE_ROWS, ActionRun, MAX_APP_PAGE_ROWS, QueryLease, QueryRun};
pub use assign::{
    Access, Assign, Assignee, MAX_TASK, ModelPick, NamedAgent, NewThread, ThreadPermissions, Worker,
};
pub use attachment::{Attachment, AttachmentId, MAX_ATTACHMENT, Media, PART, Upload};
pub use automation::{
    Attention, Automation, AutomationSetup, CellInput, LastRun, MAX_AUTOMATION_TEXT,
    MAX_AUTOMATIONS, MAX_CONDITIONS, MAX_STEPS, Ran, Step, Trigger,
};
pub use broken_reference::{Broken, Part, Problem};
pub use calculation::{
    Calculation, Line, LineSetup, LineStyle, MAX_DEPTH, MAX_LABEL, MAX_LINES, Used,
};
pub use capability::{
    CapabilityEdit, CapabilityRef, CapabilityTree, InstructionEntry, McpConnects, McpServerEntry,
    SkillEntry, SkillFile,
};
pub use capability_folder::{CapabilityFolder, CliEntry, FolderItem, FolderKind};
pub use capability_sent::{CapabilityKind, CapabilityName, ForHost, SentCapabilities};
pub use capability_set::{CapabilitySet, ExportedSet};
pub use capability_taken::{TakenOver, TakenSet, TakenSets, cut_name, unlike};
pub use capability_tools::{MAX_TOOLS, ToolChoice};
pub use capability_transfer::CapabilityExport;
pub use chart::{
    Chart, ChartKind, ChartPoint, ChartSetup, ChartSource, ChartValue, MAX_CHART_POINTS,
};
pub use cli_search::PageSearch;
pub use clipboard_cells::{
    Clipboard, MAX_PASTED_BYTES, MAX_PASTED_CELLS, MAX_PASTED_ROWS, holds_cells, read_cells,
};
pub use conversation::{
    Conversation, ConversationThread, MAX_CONVERSATION_HEIGHT, MAX_CONVERSATION_TEXT,
    MIN_CONVERSATION_HEIGHT,
};
pub use database::{
    Conversion, Database, Field, LinkedRow, MAX_FIELDS, MAX_FILES, MAX_OPTIONS, NumberFormat,
    NumberStyle, Row, SelectOption, Surplus,
};
pub use database_query::{Filter, GroupUnit, MAX_FILTER_TEXT, Match, RowQuery, Rows, Sort};
pub use drawing::{
    Anchor, Binding, Content, Drawing, DrawingStyle, Element, ElementChange, Frame, InkColor,
    MAX_BOARD_POINTS, MAX_DOC_PAGES, MAX_DRAWING_ELEMENTS, MAX_DRAWING_POINTS, MAX_ELEMENT_TEXT,
    MAX_ELEMENTS, MAX_POINTS, Pen, Shape,
};
pub use formula::{
    Failure, Formula, MAX_FORMULA, MAX_NESTING, MAX_TEXT, Operand, Reference, Resolve, Syntax,
    Value,
};
pub use found_field::{NewField, Typed, TypedCell};
pub use found_kind::{FoundKind, RowNames, find_kind};
pub use grouping::{Group, Groups, SubCell, SubGroup, SubGrouping, SubGroups};
pub use history::{Action, CopiedRun, Document, Operation, Permission, Purge, RevertKind};
pub use id::{
    ActionId, AgentProfileId, AreaId, AutomationId, BlockId, CliId, ElementId, FieldId, FolderId,
    LineId, OptionId, PageId, ParagraphId, PersonId, ProposalId, RoleId, RowId, SetId, SourceId,
    SourceTabId, TabId, ViewId,
};
pub use joined::{
    ColumnMember, Joined, JoinedColumn, JoinedTable, JoinedTables, MAX_VIEW_TABLES, ValueMember,
    ViewRow,
};
pub use joined_query::{JoinedRow, JoinedRows};
pub use markdown::{
    Item as MarkdownItem, Line as MarkdownLine, chat_blocks, chat_task_markers,
    copy as markdown_of, images as markdown_images, parse as parse_markdown,
    paste as pasted_markdown,
};
pub use markdown_growing::{GrowingMarkdown, MarkdownPatch};
pub use model::{
    Area, BlockKind, Code, GRID_COLUMNS, MAX_TILE_ROWS, PageEntry, TableEntry, Tile, View,
};
pub use mutation::{
    Actor, Applied, Cell, Changed, Created, Error, FieldKind, Left, Limit, Mutation, Origin, Place,
    Regroup, Request, TextStyle, ValueChange,
};
pub use numbering::IdOffer;
pub use pasted_table::MadeTable;
pub use private_text::{MAX_PRIVATE_TEXT, PrivateText, PrivateTextStore};
pub use proposal::{FromTemplate, Proposal, Under};
pub use repository_link::{GithubView, github_view};
pub use review::{
    CodeReview, Pending, ReviewMarks, ReviewState, by_agent, reverting, reviewable, settled,
    targets,
};
pub use revision::{Entry, EntryQuery, SAVE_POINT_GAP_MS, TYPING_PAUSE_MS, Version};
pub use revision_changes::{ObjectChange, VersionMarks};
pub use revision_restore::RowVersion;
pub use role::{
    Allows, Capability, Grant, MAX_GRANTS, MAX_ROLE_NAME, MAX_ROLES, Role, RoleSetup, Sensitive,
    Target, Template,
};
pub use row_page::RowPlace;
pub use search::{
    Found, Hit, INDEX_VERSION, IndexEntry, IndexMatch, IndexWrite, block_of, is_chunk_of,
    search_words,
};
pub use section::{Paragraph, Run, SectionEdit, TextMark};
pub use shown_id::{MAX_PREFIX, NumberedId};
pub use skipped_step::{SkipReason, Skipped, SkippedStep, StepKind};
pub use source::{SourceEntry, SourceKind, SourceUser};
pub use source_file::{
    Column, FileEntry, MAX_SOURCE_FILE, Shown, SourceFile, SourceTable, list_source, read_source,
};
pub use source_repository::Repository;
pub use source_tab::{SourceFilter, SourceList, SourceTab, SourceTabSetup};
pub use start::{AssignedRow, Order, Start, StartState};
pub use step_condition::{AutomationStep, PlannedStep, TestPlan};
pub use store::{
    Commit, KeptKind, LOOSE_CHUNKS, MAX_ARMED, MAX_KEPT_ROWS, MAX_LOOSE_BYTES, MemoryStore, Store,
    Write, check_kept,
};
pub use tab::{GroupLimit, Layout, MAX_TABS, Tab, TabSetup};
pub use table_change::{FieldChange, NewOption, RowChange, RowCount, TableChange};
pub use table_fill::{Fill, Filled, FilledCell, MAX_FILL_SHOWN};
pub use table_paste::{
    Answers, Misfit, Paste, PasteAnswer, PasteReport, PasteTarget, Pasted, Question,
};
pub use table_range::{CellRange, RangeRow, RangeSummary, RangeTable};
pub use template::{Copied, CopiedPart};
pub use tidy::{LooseDocument, PackedDocument};
pub use total::{FieldTotal, Total};
pub use typed_text::{Given, Region};
pub use workspace::{MAX_DEVICE_KEY, MAX_DEVICE_VALUE, MAX_DEVICE_VALUES, Workspace};
pub use workspace_markdown::{
    Export, LeftOut, MarkdownFile, MarkdownImage, PAGE_LINK, SOURCE_LINK, SourceLink,
    resolve as resolve_markdown_path, source_link, source_reference,
};
pub use workspace_table::Dependent;

#[cfg(test)]
mod tests;
