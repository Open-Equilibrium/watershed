use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use meta_harness_core::{Service, Trial, settle, undo};
use meta_harness_launcher::{
    COPIES, DATABASES, FromVersion, Installation, ToVersion, this_program,
};
use tokio::sync::{mpsc, watch};

use crate::update::Refusals;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Order {
    Wait,
    Open,
    Stop,
}

pub(crate) async fn serve(home: PathBuf) -> Result<(), String> {
    let may_serve = {
        let home = home.clone();
        move || crate::install::may_serve(&home)
    };
    let config = crate::service_config(home.clone())?;
    let started = Service::start_if(config, may_serve);
    let (orders, refusals) = orders();
    until_stopped(started, home, orders, refusals).await
}

pub(crate) async fn try_out(home: PathBuf) -> Result<(), String> {
    let (orders, refusals) = orders();
    let trial = Trial {
        verify_backup: |home| {
            let program = this_program()?;
            let installation = Installation::of_version(&program).map_err(
                |_| "A database change needs a backup and trial by the running launcher.",
            )?;
            let databases = databases(home);
            let databases = databases.each_ref().map(PathBuf::as_path);
            installation.check_trial(&program, home, &databases, &DATABASES)
        },
        prepared: Box::pin(opened(orders.clone())),
        started: Box::new(|| say(&FromVersion::Ready)),
    };
    let config = crate::service_config(home.clone())?;
    let tried = Service::start_on_trial(config, trial);
    let ended = until_stopped(tried, home, orders, refusals).await;
    if let Err(reason) = &ended {
        say(&FromVersion::Failed {
            reason: reason.clone(),
        });
    }
    ended
}

pub(crate) async fn settled(home: PathBuf) -> Result<(), String> {
    settle(&home).await
}

pub(crate) async fn undone(home: PathBuf) -> Result<(), String> {
    undo(&home, COPIES).await
}

async fn until_stopped(
    start: impl Future<Output = Result<Service, String>>,
    home: PathBuf,
    orders: watch::Receiver<Order>,
    refusals: Refusals,
) -> Result<(), String> {
    let stopped = async {
        tokio::select! {
            () = crate::stopped() => {}
            () = stop(orders) => {}
        }
    };
    let mut stopped = std::pin::pin!(stopped);
    let service = tokio::select! {
        started = start => started?,
        () = &mut stopped => return Ok(()),
    };
    if let Ok(updates) = crate::update::updates(home, refusals) {
        service.allow_updates(updates);
    }
    crate::serve_until(service, stopped).await;
    Ok(())
}

async fn opened(mut orders: watch::Receiver<Order>) -> Result<(), String> {
    say(&FromVersion::Prepared);
    match orders.wait_for(|order| *order != Order::Wait).await {
        Ok(order) if *order == Order::Open => Ok(()),
        _ => Err("Meta-Harness was stopped before it opened.".to_owned()),
    }
}

async fn stop(mut orders: watch::Receiver<Order>) {
    let _ = orders.wait_for(|order| *order == Order::Stop).await;
}

pub(crate) fn databases(home: &Path) -> [PathBuf; 2] {
    [home.to_owned(), home.join("t3/userdata")]
}

fn orders() -> (watch::Receiver<Order>, Refusals) {
    let (order, orders) = watch::channel(Order::Wait);
    let (refusal, refusals) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            match serde_json::from_str(&line) {
                Ok(ToVersion::Open) => drop(order.send_replace(Order::Open)),
                Ok(ToVersion::Refused { reason }) => drop(refusal.send(reason)),
                _ => {}
            }
        }
        order.send_replace(Order::Stop);
    });
    (orders, refusals)
}

pub(crate) fn say(message: &FromVersion) {
    let line = serde_json::to_string(message).expect("messages serialize");
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}
