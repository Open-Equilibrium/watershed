use flutter_rust_bridge::frb;
use liquid_core::Tab;

use super::automation::BridgeWorker;
use super::calculation::BridgeValueKind;
use super::media::BridgeMedia;
use super::workspace::BridgeMutation;
use crate::given::given;
use crate::message::message;
use crate::mirror::Mirror;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeFieldKind {
    Text,
    Number,
    Select,
    Date,
    Checkbox,
    File,
    Formula,
    Button,
    Link,
    Agent,
    Id,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeFieldUse {
    Group,
    Sort,
    Filter,
    Sum,
    ChartGroup,
    OverTime,
    Watch,
    Condition,
    Set,
    Copy,
    Read,
    Fill,
    Write,
    Convert,
}

#[frb(sync)]
pub fn kinds_for(wanted: BridgeFieldUse) -> Vec<BridgeFieldKind> {
    crate::mirror::database::kinds_for(wanted)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeCellKind {
    Empty,
    Text,
    Number,
    Select,
    Date,
    Checkbox,
    Files,
    Links,
    Options,
    Agent,
    Id,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLinkedRow {
    pub id: String,
    pub name: String,
    #[frb(default = false)]
    pub page: bool,
    pub shown_id: Option<String>,
    pub table: Option<String>,
    pub moved: Option<String>,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeCell {
    pub kind: BridgeCellKind,
    pub text: Option<String>,
    pub number: f64,
    pub checked: bool,
    pub files: Vec<BridgeMedia>,
    pub links: Vec<BridgeLinkedRow>,
    #[frb(default = "const []")]
    pub options: Vec<String>,
    pub worker: Option<BridgeWorker>,
    #[frb(default = false)]
    pub shared: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSort {
    pub field: String,
    pub descending: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMatch {
    Empty,
    NotEmpty,
    Is,
    Contains,
    Between,
    IsNot,
    Above,
    Below,
    ThisRow,
    AnyOf,
    AllOf,
    NoneOf,
    Moving,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMovingDate {
    Today,
    Tomorrow,
    ThisWeek,
    NextSevenDays,
    ThisMonth,
    PastSevenDays,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeFilter {
    pub field: String,
    pub matches: BridgeMatch,
    pub value: Option<BridgeCell>,
    pub until: Option<String>,
    pub moving: Option<BridgeMovingDate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeGroupUnit {
    Day,
    Week,
    Month,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeLayout {
    Table,
    Board,
    Calendar,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeGroupLimit {
    pub field: String,
    pub value: BridgeCell,
    pub rows: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeEmptyGroups {
    pub field: String,
    pub shown: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeHiddenGroup {
    pub field: String,
    pub value: BridgeCell,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeTab {
    pub id: String,
    pub name: String,
    pub layout: BridgeLayout,
    pub group: Option<String>,
    pub group_unit: Option<BridgeGroupUnit>,
    pub cards: Option<Vec<String>>,
    pub date: Option<String>,
    pub week: bool,
    pub sorts: Vec<BridgeSort>,
    pub filters: Vec<BridgeFilter>,
    pub folded: Vec<BridgeCell>,
    pub totals: Vec<BridgeFieldTotal>,
    pub sub_group: Option<String>,
    #[frb(default = "const []")]
    pub sub_folded: Vec<BridgeCell>,
    #[frb(default = "const []")]
    pub limits: Vec<BridgeGroupLimit>,
    #[frb(default = "const []")]
    pub empty_groups: Vec<BridgeEmptyGroups>,
    #[frb(default = "const []")]
    pub hidden: Vec<BridgeHiddenGroup>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeTotal {
    Sum,
    Average,
    Count,
    Min,
    Max,
    Empty,
    Filled,
    Formula,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFieldTotal {
    pub field: String,
    pub total: BridgeTotal,
    pub formula: Option<String>,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeGroup {
    pub value: BridgeCell,
    pub count: i64,
    #[frb(default = 0)]
    pub again: i64,
    #[frb(default = 0)]
    pub spread: i64,
    pub rows: Vec<BridgeRow>,
    pub totals: Vec<BridgeComputed>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeSubGroup {
    pub group: BridgeGroup,
    pub cells: Vec<BridgeSubCell>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeSubCell {
    pub at: i64,
    pub count: i64,
    pub rows: Vec<BridgeRow>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeSubGrouping {
    pub field: String,
    pub folded: Vec<BridgeCell>,
    pub hidden: Vec<BridgeCell>,
    pub most: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeRegroup {
    pub field: String,
    pub value: BridgeCell,
    pub from: Option<BridgeCell>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeDatabase {
    pub name: String,
    pub fields: Vec<BridgeField>,
    pub page_template: Option<String>,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeField {
    pub id: String,
    pub name: String,
    pub kind: BridgeFieldKind,
    pub options: Vec<BridgeOption>,
    pub formula: String,
    pub format: Option<BridgeNumberFormat>,
    pub address: Option<BridgeAddressKind>,
    pub link: Option<String>,
    #[frb(default = "")]
    pub prefix: String,
    #[frb(default = false)]
    pub several: bool,
    #[frb(default = false)]
    pub found: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAddressKind {
    Url,
    Email,
    Phone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeNumberStyle {
    Plain,
    Percent,
    Currency,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeNumberFormat {
    pub style: BridgeNumberStyle,
    pub currency: String,
    pub decimals: Option<u8>,
    pub thousands: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeOption {
    pub id: String,
    pub name: String,
    pub color: i64,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeRow {
    pub id: String,
    pub cells: Vec<BridgeFieldCell>,
    pub computed: Vec<BridgeComputed>,
    #[frb(default = "const []")]
    pub marks: Vec<BridgeAiMark>,
    pub outside: Option<BridgeOutside>,
    #[frb(default = false)]
    pub page: bool,
    #[frb(default = 0)]
    pub comments: i64,
    pub table: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeOutside {
    Unchecked,
    Held,
    Unfit,
    Passed,
    LetThrough,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMarkState {
    Filled,
    Unsure,
    Waits,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeChance {
    pub option: Option<String>,
    pub checked: bool,
    pub percent: u8,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAiMark {
    pub id: String,
    pub field: String,
    pub at: i64,
    pub automation: String,
    pub state: BridgeMarkState,
    pub computer: Option<String>,
    #[frb(default = false)]
    pub here: bool,
    pub chances: Vec<BridgeChance>,
    pub unsure: Option<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeComputed {
    pub field: String,
    pub value: String,
    pub kind: BridgeValueKind,
    pub number: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeNewValue {
    pub field: String,
    pub values: Vec<BridgeCell>,
}

#[frb(sync)]
pub fn tab_after(tab: BridgeTab, edit: BridgeMutation) -> Result<BridgeTab, String> {
    let mut setup = tab.to_core()?;
    setup.edit(&edit.to_core()?).map_err(message)?;
    let id = given(&tab.id, "tab")?;
    Ok(Tab { id, setup }.mirror())
}

#[frb(sync)]
pub fn values_that_stay(filters: Vec<BridgeFilter>, week_begins: i64) -> Vec<BridgeNewValue> {
    crate::mirror::database::values_that_stay(&filters, week_begins)
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeFieldCell {
    pub field: String,
    pub value: BridgeCell,
}
