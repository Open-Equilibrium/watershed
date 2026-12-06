/// Tests that set or read the process-wide thread listing take this lock, so parallel tests do not race.
pub(crate) static LISTING: std::sync::Mutex<()> = std::sync::Mutex::new(());

mod agent;
mod app_draft;
mod app_query;
mod app_view;
mod automation;
mod calculation;
mod channel;
mod convert;
mod database;
mod details;
mod drawing;
mod grants;
mod handoff;
mod history;
mod hosts;
mod markdown;
mod media;
mod proposals;
mod record;
mod role;
mod session;
mod skills;
mod source;
mod stream;
mod workspace;
