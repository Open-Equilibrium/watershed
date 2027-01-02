mod address_kind;
mod agent;
mod agent_grant;
mod agent_link;
mod agent_turn;
mod ai_mark;
mod app;
mod app_check;
mod app_checks;
pub use address_kind::AddressKind;
pub use app_checks::{CheckDone, CheckRun, MAX_CHECK_SESSIONS};
mod app_cli;
mod app_copy;
mod app_draft;
mod app_files;
mod app_font;
mod app_render;
mod app_run;
mod app_tables;
mod assign;
mod attachment;
mod automation;
mod block_turn;
mod broken_reference;
mod calculation;
mod callout;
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
mod capability_transfer;
mod cell_writer;
mod change_rows;
mod chart;
mod chart_axis;
mod chart_moves;
mod chart_past;
mod chart_problem;
mod chart_sum;
mod cli;
mod cli_automation;
mod cli_chart;
mod cli_comment;
mod cli_field;
mod cli_files;
mod cli_move;
mod cli_page;
mod cli_search;
mod cli_shape;
mod cli_table;
mod cli_view;
mod clipboard_cells;
mod clock;
#[cfg(feature = "test-clock")]
pub use clock::passed;
mod comment;
mod comparison;
mod connection;
mod conversation;
mod copies;
mod csv_file;
mod database;
mod database_query;
mod distinct;
mod drawing;
mod dry_run;
mod due;
mod edit_guard;
mod editors;
mod embed;
mod fill;
mod fill_queue;
mod fill_run;
mod fill_trial;
mod formula;
mod found_field;
mod found_kind;
mod grouping;
mod history;
mod id;
mod import_plan;
mod import_reading;
mod import_write;
mod inverse;
mod inverse_cells;
mod inverse_moment;
mod inverse_sequence;
mod inverse_shown;
mod inverse_staying;
mod joined;
mod joined_query;
mod library;
mod link_index;
mod linked_from;
pub use linked_from::{LinkKind, LinkSource, LinkedFrom};
mod liquid_template;
mod local_model;
mod loss;
mod markdown;
mod markdown_escape;
mod markdown_growing;
mod markdown_limits;
mod marked_version;
mod marks;
mod mcp_value;
mod mean;
mod mention;
mod model;
mod moving_date;
mod mutation;
mod new_row;
mod numbering;
mod order;
mod outline;
mod outside_row;
mod page_edit;
mod page_lines;
mod page_sheet;
mod page_template;
mod passage_change;
mod past;
mod paste_fit;
mod paste_questions;
mod pasted_table;
mod patch;
mod places;
mod private_text;
mod proposal;
mod proposal_inputs;
mod purge;
mod trash;
pub use trash::{TrashItem, Trashed};
mod references;
mod repository_link;
mod restoring;
mod review;
mod review_lines;
mod review_replay;
mod review_stand;
mod review_text;
mod review_work;
mod revision;
mod revision_changes;
mod revision_hidden;
mod revision_holds;
mod revision_restore;
mod revision_stays;
mod revision_undo;
mod revision_went;
mod role;
mod root_map;
mod routine_request;
mod row_json;
mod row_merge;
mod row_merge_settings;
mod row_message;
mod row_move;
mod row_move_offer;
mod row_move_reads;
mod row_move_undo;
mod row_order;
mod row_page;
mod rows_deed;
mod run_failure;
mod run_history;
mod search;
mod section;
mod text_mention;
pub use text_mention::mention_days;
mod excel;
mod section_value;
mod several_rows;
mod shared_start;
mod shown_id;
mod skill_file;
mod skipped_step;
mod sort_key;
mod source;
mod source_file;
mod source_listing;
mod source_read;
mod source_repository;
mod source_tab;
mod start;
mod step_condition;
mod store;
mod tab;
mod table_change;
mod table_export;
mod table_fill;
mod table_import;
mod table_new;
mod table_paste;
mod table_range;
mod template;
mod template_automation;
mod template_brought;
mod template_file;
mod template_preview;
mod template_read;
mod template_save;
mod template_write;
mod text_diff;
mod tidy;
mod told_automation;
mod told_name;
mod total;
mod trial;
mod typed_text;
mod typing;
mod value_link;
mod values;
mod waiting_run;
mod workspace;
mod workspace_commit;
pub use agent::{LIQUID_AI, OTHER_AGENTS, sensitive_kind};
pub use agent_grant::{AgentGrant, GrantState, Lister, MAX_AGENT_GRANTS};
pub use agent_link::{ChosenPairing, HeldLink, LinkedAgentHost, callable, link_of, no_access};
pub use liquid_template::TemplateEntry;
pub use template_automation::MissingPart;
pub use template_preview::{PreviewTable, TemplatePreview};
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
mod zone;
pub use zone::{device_zone, local_minute, stored_date, time_zones};

pub use agent_turn::{AgentTurn, EntryTurn, TurnPlace};
pub use ai_mark::{AiMark, Chance, Choice, MarkState};
pub use app::{
    AppAction, AppBlock, AppCall, AppConnection, AppEntry, AppLoad, AppRuntime, AppSummary,
    OpenedApp, read_set_touched,
};
pub use app_draft::{
    AppDraft, AppVersion, ChangeKind, DraftChange, MAX_SUMMARY_BYTES, actor_label,
};
pub use app_files::{AppAsset, AppFiles, MAX_APP_ASSET_BYTES, MAX_APP_ASSETS, MAX_APP_BYTES};
pub use app_font::AppFontFamily;
pub use app_render::{AppRender, OpenRender, ReadAsset};
pub use app_run::{APP_PAGE_ROWS, ActionRun, AppLease, MAX_APP_PAGE_ROWS, QueryRun};
pub use app_tables::AppDrops;
pub use assign::{
    Access, Assign, Assignee, MAX_TASK, ModelPick, NamedAgent, NewThread, ThreadPermissions,
    Worker, fingerprint,
};
pub use attachment::{Attachment, AttachmentId, MAX_ATTACHMENT, Media, PART, Upload};
pub use automation::{
    Attention, Automation, AutomationSetup, CellInput, LastRun, MAX_AUTOMATION_TEXT,
    MAX_AUTOMATIONS, MAX_CONDITIONS, MAX_STEPS, Ran, Repeat, Step, Trigger,
};
pub use block_turn::BlockTurn;
pub use broken_reference::{Broken, Part, Problem};
pub use calculation::{
    Calculation, Line, LineSetup, LineStyle, MAX_DEPTH, MAX_LABEL, MAX_LINES, Used,
};
pub use callout::{Callout, CalloutKind};
pub use capability::{
    CapabilityEdit, CapabilityRef, CapabilityTree, InstructionEntry, McpConnects, McpServerEntry,
    SkillEntry, SkillFile,
};
pub use capability_folder::{CapabilityFolder, CliEntry, FolderItem, FolderKind};
pub use capability_sent::{CapabilityKind, CapabilityName, ForHost, SentCapabilities};
pub use capability_set::{CapabilitySet, ExportedSet};
pub use capability_taken::{CapabilityVersions, TakenOver, TakenSet, TakenSets, cut_name, unlike};
pub use capability_transfer::CapabilityExport;
pub use change_rows::{CellChange, ChangeRows, MAX_CHANGED_ROWS, PlannedRow};
pub use chart::{
    Chart, ChartKind, ChartPoint, ChartSetup, ChartSource, ChartValue, MAX_CHART_POINTS,
};
pub use chart_axis::{ChartAxis, ChartEdge, MAX_CHART_STEPS};
pub use chart_moves::{ChartMoves, MovedCell, MovedRow, RowTurn};
pub use chart_past::{ChartRead, DrawnAt, MAX_PAST_BYTES, OverTime};
pub use chart_problem::ChartProblem;
pub use cli_chart::ChartName;
pub use cli_search::PageSearch;
pub use clipboard_cells::{
    Clipboard, MAX_PASTED_BYTES, MAX_PASTED_CELLS, MAX_PASTED_ROWS, TableCells, cells_for_table,
    read_cells,
};
pub use comment::{Comment, MAX_COMMENT, MAX_COMMENTS, QuotedPassage};
pub use comparison::TEXT_LIMIT;
pub use conversation::{
    Conversation, ConversationThread, MAX_CONVERSATION_HEIGHT, MAX_CONVERSATION_TEXT,
    MIN_CONVERSATION_HEIGHT,
};
pub use csv_file::{CsvFile, MAX_IMPORTED_CELLS, MAX_IMPORTED_ROWS, read_csv};
pub use database::{
    Database, Field, LinkedRow, MAX_FIELDS, MAX_FILES, MAX_OPTIONS, NumberFormat, NumberStyle, Row,
    SelectOption, Surplus,
};
pub use database_query::{Filter, GroupUnit, MAX_FILTER_TEXT, Match, RowQuery, Rows, Sort};
pub use drawing::{
    Anchor, Binding, Content, Drawing, DrawingStyle, Element, ElementChange, Frame, InkColor,
    MAX_BOARD_POINTS, MAX_DOC_PAGES, MAX_DRAWING_ELEMENTS, MAX_DRAWING_POINTS, MAX_ELEMENT_TEXT,
    MAX_ELEMENTS, MAX_POINTS, Pen, Shape,
};
pub use embed::{Embed, MAX_EMBED_TEXT};
pub use fill::{Fill, FillLimit, Filled, MAX_LIKE};
pub use fill_queue::{Decided, Task, Work};
pub use fill_run::{Asking, MAX_FAILURES, MAX_FILLED_AT_ONCE};
pub use fill_trial::{MAX_TRIED, MIN_TRIED, Trial, TrialCount};
pub use formula::{
    Failure, Formula, MAX_FORMULA, MAX_NESTING, MAX_TEXT, Operand, Reference, Resolve, Syntax,
    Value, typed_formula,
};
pub use found_field::{Conversion, NewField, Typed, TypedCell};
pub use found_kind::{FoundKind, RowNames, find_kind};
pub use grouping::{Group, Groups, SubCell, SubGroup, SubGrouping, SubGroups};
pub use history::{Action, CopiedRun, Document, Operation, Permission, Purge, RevertKind};
pub use id::{
    ActionId, AgentProfileId, AreaId, AutomationId, BlockId, CalloutId, CliId, CommentId,
    ElementId, FieldId, FolderId, LineId, OptionId, PageId, ParagraphId, PersonId, ProposalId,
    RoleId, RowId, SetId, SourceId, SourceTabId, TabId, ViewId,
};
pub use joined::{
    ColumnMember, Joined, JoinedColumn, JoinedTable, JoinedTables, MAX_VIEW_TABLES, ValueMember,
    ViewRow,
};
pub use joined_query::{JoinedRow, JoinedRows};
pub use library::LibraryItem;
pub use local_model::{
    Answer, Ask, Example, LocalModel, ModelFailure, ModelInfo, ModelState, Progress, Question,
};
pub use loss::{FieldLoss, Loss, LostValue};
pub use markdown::{
    Item as MarkdownItem, Line as MarkdownLine, chat_blocks, chat_task_markers,
    clipboard as clipboard_markdown, copy as markdown_of, images as markdown_images,
    parse as parse_markdown, paste as pasted_markdown,
};
pub use markdown_growing::{GrowingMarkdown, MarkdownPatch};
pub use mention::{
    CommentQuote, KnownAgents, MAX_MENTIONS, Mentioned, comment_parts, mentioned_names,
};
pub use model::{
    Area, BlockKind, Code, GRID_COLUMNS, MAX_TILE_ROWS, PageEntry, TableEntry, Tile, View,
};
pub use moving_date::{MeantDays, MovingDate};
pub use mutation::{
    Actor, Applied, Cell, Changed, Created, Error, FieldKind, Left, Limit, Mutation, Origin, Place,
    Regroup, Request, TabTarget, TextStyle, Unopened, ValueChange,
};
pub use new_row::values_that_stay;
pub use numbering::IdOffer;
pub use outline::Heading;
pub use outside_row::{HeldRow, Misfit, Outside, OutsideState};
pub use page_edit::{MAX_PASSAGES, Passage, PassageError};
pub use pasted_table::MadeTable;
pub use places::RevisedPlace;
pub use private_text::{MAX_PRIVATE_TEXT, PrivateText, PrivateTextStore};
pub use proposal::{FromTemplate, Proposal, Under};
pub use repository_link::{GithubView, github_view};
pub use restoring::{Restored, Restoring};
pub use review::{
    CodeReview, FieldMark, Pending, ReviewCursor, ReviewMarks, ReviewState, by_agent, reverting,
    reviewable, settled, targets,
};
pub use review_lines::{ChangeLine, ThreadChanges};
pub use review_work::WorkedOn;
pub use revision::{Entry, EntryQuery, TYPING_PAUSE_MS};
pub use revision_changes::{ChangePlace, ObjectChange, ProposedChanges};
pub use revision_restore::VersionDocuments;
pub use revision_stays::{Stays, StaysWhy};
pub use revision_undo::Revision;
pub use revision_went::Went;
pub use role::{
    Allows, Capability, Grant, MAX_GRANTS, MAX_ROLE_NAME, MAX_ROLES, Role, RoleSetup, Sensitive,
    Target, Template,
};
pub use routine_request::{RoutineBar, RoutineRequest, RoutineState, RoutineTimes};
pub use row_merge::{Prefer, RowMerge};
pub use row_move::{FieldMove, MAX_MOVED_ROWS};
pub use row_move_offer::{Landing, MoveOffer, OfferedField, OfferedTitle, StaysBehind};
pub use row_move_undo::{MoveBack, MovedSince, Since};
pub use row_page::RowPlace;
pub use rows_deed::{
    AgentsAgreed, AgentsAnswer, AgentsAsked, AskedBy, GroupsShown, NamedStart, RowsDeed, RowsDone,
    RowsShown,
};
pub use run_failure::RunFailure;
pub use search::{
    Found, Hit, INDEX_VERSION, IndexEntry, IndexMatch, IndexWrite, block_of, is_chunk_of,
    search_words,
};
pub use section::{Paragraph, Run, SectionEdit, TextMark};
pub use section_value::NOT_COMPUTED;
pub use several_rows::{HeldInField, HeldInRows, HeldPart, RowsEdit};
pub use shared_start::{LeftRow, MAX_ROWS_TOGETHER, OrderRow, OtherRow, SharedThreads, TakenOut};
pub use shown_id::{MAX_PREFIX, NumberedId};
pub use skipped_step::{SkipReason, Skipped, SkippedStep, StepKind};
pub use source::{SourceEntry, SourceKind, SourceUser};
pub use source_file::{
    Column, FolderEntries, MAX_SOURCE_FILE, Shown, SourceFile, SourceFileEntry, SourceTable,
    list_source, read_source,
};
pub use source_listing::{Listed, ListedFile, MAX_LISTED, list_files};
pub use source_repository::SourceRepository;
pub use source_tab::{SourceFilter, SourceList, SourceTab, SourceTabSetup};
pub use start::{AssignedRow, Order, Start, StartFor, StartState};
pub use step_condition::{
    AutomationStep, ConditionSaid, PlannedStep, Said, TestPlan, condition_said, told,
};
pub use store::{
    Commit, KeptKind, LOOSE_CHUNKS, MAX_ARMED, MAX_KEPT_ROWS, MAX_LOOSE_BYTES, MemoryStore, Store,
    Write, check_kept,
};
pub use tab::{
    EmptyGroups, GroupLimit, HiddenGroup, ItemsChange, Keyed, Layout, MAX_TABS, Tab, TabChange,
    TabSetup,
};
pub use table_change::{FieldChange, NewOption, RowChange, RowCount, TableChange};
pub use table_export::{ExportFormat, ExportPart, TableExport};
pub use table_fill::{CellFill, CellsFilled, FilledCell, MAX_FILL_SHOWN};
pub use table_import::{
    ColumnCheck, ColumnMisfit, ColumnTo, ImportCheck, ImportChoices, ImportMisfit, ImportPlace,
    ImportProgress, Imported, ImportedCell, ImportedChange, ImportedFile, ImportedTable, SameRows,
    SheetCheck, SheetChoices, TableImport,
};
pub use table_new::FieldSetup;
pub use table_paste::{
    Answers, Paste, PasteAnswer, PasteMisfit, PasteQuestion, PasteReport, PasteTarget, Pasted,
};
pub use table_range::{CellRange, RangeRow, RangeSummary, RangeTable};
pub use text_diff::{DiffLine, changed_lines, differing_lines, ignoring_spaces, patch_lines};
pub use tidy::{BIG_LOOSE_CHUNKS, LooseDocument, PackedDocument};
pub use told_name::quoted;
pub use total::{FieldTotal, Total};
pub use typed_text::{Given, ReadNumber, Region, rounded_number, typed_number};
pub use waiting_run::{AskState, OpenRow, RowsWaiting, Waiting};
pub use workspace::{MAX_DEVICE_KEY, MAX_DEVICE_VALUE, MAX_DEVICE_VALUES, Workspace};
pub use workspace_markdown::{
    Export, LeftOut, MarkdownFile, MarkdownImage, PAGE_LINK, SOURCE_LINK, SourceLink,
    resolve as resolve_markdown_path, source_link, source_reference,
};
pub use workspace_table::{Dependent, TableLoss};

pub mod shared_types {
    pub use crate::{
        AddressKind, Allows, AppAction, AppConnection, AppEntry, AssignedRow, BlockTurn,
        CalloutKind, CapabilityFolder, ChartKind, ChartPoint, ChosenPairing, Clipboard,
        ColumnMember, Conversation, ConversationThread, DrawingStyle, DrawnAt, Embed, FieldKind,
        FillLimit, FolderKind, ImportMisfit, LineSetup, LineStyle, LinkKind, LinkedAgentHost,
        LostValue, MarkdownFile, Misfit, MissingPart, NamedAgent, OpenRow, OtherRow, OutsideState,
        Pen, RowTurn, Sensitive, SourceFilter, SourceRepository, SourceTabSetup, SourceUser,
        StaysWhy, TakenOut, Template, TemplateEntry, Tile, ValueMember,
    };
}

#[cfg(test)]
mod tests;
