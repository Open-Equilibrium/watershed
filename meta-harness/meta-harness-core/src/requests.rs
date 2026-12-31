const ANSWERED_BY_SERVICE: &str = "The service answers this itself.";

macro_rules! requests {
    ($name:ident of $client:ident answered by $target:ty $(as $place:ident)? { $($rows:tt)* }) => {
        described!($name of $client ($($place: $target)?) { $($rows)* });
        dispatched!($name on $target { $($rows)* });
    };
    ($name:ident of $client:ident { $($rows:tt)* }) => {
        described!($name of $client () { $($rows)* });
    };
}

macro_rules! described {
    ($name:ident of $client:ident ($($place:ident: $target:ty)?) {
        $([$class:expr] $variant:ident
            $(($($arg:ident: $arg_type:ty),*))?
            $({$($(#[$meta:meta])* $field:ident: $field_type:ty),* $(,)?})?
            $(=> $method:ident -> $answer:ty $(, $how:ident)?
                $(= $door:ident($($lead:ident,)* $tag:literal, $sent:tt)
                    $(at $($part:literal),+)?)?)?;)*
    }) => {
        #[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
        #[serde(rename_all = "snake_case")]
        pub(crate) enum $name {
            $($variant $(($($arg_type),*))? $({$($(#[$meta])* $field: $field_type),*})?,)*
        }

        impl $name {
            #[cfg(test)]
            pub(crate) const CLASSES: &[(&str, &str)] =
                &[$((stringify!($variant), stringify!($class)),)*];

            #[allow(unused_variables)]
            pub(crate) fn begins<'a>(&'a self, $($place: &'a $target)?) -> Begins<'a> {
                match self {
                    $(Self::$variant $(($($arg),*))? $({$($field),*})? => $class,)*
                }
            }
        }

        impl crate::remote::$client {
            $(asked! {
                ($($($arg: $arg_type),*)? $($($field: $field_type),*)?)
                {
                    $name::$variant
                        $(($(crate::requests::field::Field::owned($arg)),*))?
                        $({$($field: crate::requests::field::Field::owned($field)),*})?
                }
                $($method $answer)?
            })*
        }
    };
}

macro_rules! asked {
    (($($arg:ident: $arg_type:ty),*) $call:block) => {};
    (($($arg:ident: $arg_type:ty),*) $call:block $method:ident $answer:ty) => {
        pub async fn $method(
            &self,
            $($arg: <$arg_type as crate::requests::field::Field>::Given<'_>,)*
        ) -> Result<$answer, String> {
            self.call($call).await
        }
    };
}

macro_rules! dispatched {
    ($name:ident on $target:ty {
        $([$class:expr] $variant:ident
            $(($($arg:ident: $arg_type:ty),*))?
            $({$($(#[$meta:meta])* $field:ident: $field_type:ty),* $(,)?})?
            $(=> $method:ident -> $answer:ty $(, $how:ident)?
                $(= $door:ident($($lead:ident,)* $tag:literal, $sent:tt)
                    $(at $($part:literal),+)?)?)?;)*
    }) => {
        impl $target {
            $(asked_of_t3! {
                ($($($arg: $arg_type),*)? $($($field: $field_type),*)?)
                $($($method $answer = $door($($lead)*) $tag $sent [$($($part),+)?])?)?
            })*
        }

        impl $name {
            #[allow(unused_variables)]
            pub(crate) async fn answer(
                &self,
                target: &$target,
                asked: crate::service::sets::Asked,
            ) -> Result<serde_json::Value, String> {
                match self {
                    $(Self::$variant $(($($arg),*))? $({$($field),*})? => answered!(
                        target,
                        ($($(crate::requests::field::Field::lent($arg)),*)?
                         $($(crate::requests::field::Field::lent($field)),*)?)
                        $($method $($how)?)?
                    ),)*
                }
            }
        }
    };
}

macro_rules! asked_of_t3 {
    (($($arg:ident: $arg_type:ty),*)) => {};
    (
        ($($arg:ident: $arg_type:ty),*)
        $method:ident $answer:ty = $door:ident($($lead:ident)*) $tag:literal $sent:tt
        [$($part:literal),*]
    ) => {
        pub async fn $method(
            &self,
            $($arg: <$arg_type as crate::requests::field::Field>::Lent<'_>,)*
        ) -> Result<$answer, String> {
            let answer = self.$door($($lead,)* $tag, serde_json::json!($sent)).await?;
            parts!($tag answer $($part)*)
        }
    };
}

macro_rules! parts {
    ($tag:literal $answer:ident) => {
        crate::t3::answer::Reply::reply($tag, $answer)
    };
    ($tag:literal $answer:ident $($part:literal)+) => {
        Ok(($(crate::t3::answer::Answer::of(crate::t3::answer::at(&$answer, $part))),+))
    };
}

macro_rules! answered {
    ($target:ident, ($($arg:expr),*) $method:ident) => {
        crate::requests::value($target.$method($($arg),*).await?)
    };
    ($target:ident, ($($arg:expr),*) $method:ident at_once) => {
        crate::requests::value($target.$method($($arg),*))
    };
    ($target:ident, ($($arg:expr),*) $($method:ident by_service)?) => {
        Err(crate::requests::ANSWERED_BY_SERVICE.to_owned())
    };
}

mod agents;
mod config;
mod field;
mod git;
mod host;
mod hosts;
mod project;
mod thread;

use serde::Serialize;
use serde_json::Value;

pub(crate) use agents::AgentsCall;
pub(crate) use config::ConfigCall;
pub(crate) use git::GitCall;
pub(crate) use host::HostCall;
pub(crate) use hosts::{HostsCall, RemoteCall};
pub(crate) use project::ProjectCall;
pub(crate) use thread::ThreadCall;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Begins<'a> {
    Nothing,
    Turn(&'a str),
    Answer(&'a str),
    Workflow(&'a str),
    Later(&'a str),
    New(crate::Permissions),
    Checked,
}

fn value(answer: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(answer).map_err(|error| error.to_string())
}
