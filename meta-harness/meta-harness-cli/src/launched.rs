use std::io::{BufRead, Write};
use std::path::PathBuf;

use meta_harness_core::{Service, Trial, settle, undo};
use meta_harness_launcher::{
    COPIES, DATABASES, FromVersion, Installation, ToVersion, this_program,
};
use tokio::sync::watch;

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
    let config = crate::service_config(home)?;
    let started = Service::start_if(config, may_serve);
    until_stopped(started, orders()).await
}

pub(crate) async fn try_out(home: PathBuf) -> Result<(), String> {
    let orders = orders();
    let trial = Trial {
        verify_backup: |home| {
            let program = this_program()?;
            let installation = Installation::of_version(&program).map_err(
                |_| "A database change needs a backup and trial by the running launcher.",
            )?;
            let databases = [home, &home.join("t3/userdata")];
            installation.check_trial(&program, home, &databases, &DATABASES)
        },
        prepared: Box::pin(opened(orders.clone())),
        started: Box::new(|| say(&FromVersion::Ready)),
    };
    let tried = async { Service::start_on_trial(crate::service_config(home)?, trial).await };
    let ended = until_stopped(tried, orders).await;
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
    orders: watch::Receiver<Order>,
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

fn orders() -> watch::Receiver<Order> {
    let (order, orders) = watch::channel(Order::Wait);
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(ToVersion::Open) = serde_json::from_str(&line) {
                order.send_replace(Order::Open);
            }
        }
        order.send_replace(Order::Stop);
    });
    orders
}

fn say(message: &FromVersion) {
    let line = serde_json::to_string(message).expect("messages serialize");
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}
