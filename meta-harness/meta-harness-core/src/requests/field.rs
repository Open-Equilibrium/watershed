use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::hosts::Access;
use crate::{
    AccountRule, ArtifactPage, AttachmentKind, Blocks, BrowserAdjust, BrowserLook, BrowserViewport,
    CarriedTools, Choices, ContentQuery, Delivery, DiffFile, DiffSource, Follows,
    HostSettingsPatch, InstanceChange, IssueEdit, IssueQuery, IssueRef, IssueScope, ItemId,
    McpServer, Media, ModelChoice, NewAgent, NewLimitSource, NewRoutine, NewTask, Outgoing,
    Permissions, ProjectSettingsPatch, PullRequestAction, PullRequestEdit, PullRequestQuery, Reach,
    RequestId, ReviewVerdict, Secret, ServerTools, SetChoice, SignInCode, TaskChange, ThreadChange,
    ToolChanges, UsageAnswer, UsagePeriod, UsageRead, ValueKind,
};

pub trait Field {
    type Given<'a>
    where
        Self: 'a;

    type Lent<'a>
    where
        Self: 'a;

    fn owned(given: Self::Given<'_>) -> Self;

    fn lent(&self) -> Self::Lent<'_>;
}

impl Field for String {
    type Given<'a> = &'a str;

    type Lent<'a>
        = &'a str
    where
        Self: 'a;

    fn owned(given: Self::Given<'_>) -> Self {
        given.to_owned()
    }

    fn lent(&self) -> Self::Lent<'_> {
        self
    }
}

impl Field for PathBuf {
    type Given<'a> = &'a Path;

    type Lent<'a>
        = &'a Path
    where
        Self: 'a;

    fn owned(given: Self::Given<'_>) -> Self {
        given.to_owned()
    }

    fn lent(&self) -> Self::Lent<'_> {
        self
    }
}

impl<T: Field> Field for Option<T> {
    type Given<'a>
        = Option<T::Given<'a>>
    where
        T: 'a;

    type Lent<'a>
        = Option<T::Lent<'a>>
    where
        Self: 'a;

    fn owned(given: Self::Given<'_>) -> Self {
        given.map(T::owned)
    }

    fn lent(&self) -> Self::Lent<'_> {
        self.as_ref().map(T::lent)
    }
}

impl<T: Clone> Field for Box<T> {
    type Given<'a>
        = &'a T
    where
        T: 'a;

    type Lent<'a>
        = &'a T
    where
        Self: 'a;

    fn owned(given: Self::Given<'_>) -> Self {
        Box::new(given.clone())
    }

    fn lent(&self) -> Self::Lent<'_> {
        self
    }
}

impl<T: Clone> Field for Vec<T> {
    type Given<'a>
        = &'a [T]
    where
        T: 'a;

    type Lent<'a>
        = &'a [T]
    where
        Self: 'a;

    fn owned(given: Self::Given<'_>) -> Self {
        given.to_vec()
    }

    fn lent(&self) -> Self::Lent<'_> {
        self
    }
}

macro_rules! copied {
    ($($name:ty),* $(,)?) => {
        $(impl Field for $name {
            type Given<'a> = Self;

            type Lent<'a> = Self;

            fn owned(given: Self) -> Self {
                given
            }

            fn lent(&self) -> Self {
                *self
            }
        })*
    };
}

macro_rules! borrowed {
    ($($name:ty),* $(,)?) => {
        $(impl Field for $name {
            type Given<'a> = &'a Self;

            type Lent<'a> = &'a Self;

            fn owned(given: &Self) -> Self {
                given.clone()
            }

            fn lent(&self) -> &Self {
                self
            }
        })*
    };
}

macro_rules! taken {
    ($($name:ty),* $(,)?) => {
        $(impl Field for $name {
            type Given<'a> = Self;

            type Lent<'a> = &'a Self;

            fn owned(given: Self) -> Self {
                given
            }

            fn lent(&self) -> &Self {
                self
            }
        })*
    };
}

copied!(
    bool,
    i64,
    u16,
    u32,
    u64,
    Access,
    AttachmentKind,
    Delivery,
    ItemId,
    Permissions,
    ReviewVerdict,
    UsageAnswer,
    UsageRead,
    ValueKind
);

borrowed!(
    AccountRule,
    ArtifactPage,
    BrowserAdjust,
    BrowserLook,
    BrowserViewport,
    DiffFile,
    DiffSource,
    HostSettingsPatch,
    IssueEdit,
    IssueQuery,
    IssueRef,
    IssueScope,
    ModelChoice,
    NewLimitSource,
    ProjectSettingsPatch,
    PullRequestAction,
    PullRequestEdit,
    PullRequestQuery,
    Reach,
    RequestId,
    ThreadChange,
    UsagePeriod
);

taken!(BTreeMap<String, bool>, Blocks, CarriedTools, Choices, ContentQuery, Follows, InstanceChange, McpServer, Media, NewAgent, NewRoutine, NewTask, Outgoing, Secret, ServerTools, SetChoice, SignInCode, TaskChange, ToolChanges, Value);
