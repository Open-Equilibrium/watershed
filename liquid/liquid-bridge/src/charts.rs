use liquid_channel::Failure;
use liquid_core::{Chart, ChartRead, OverTime, Zone};

use crate::api::chart::BridgeZoneOffset;
use crate::api::replica::LiquidWorkspace;
use crate::state::Inner;

const TRIES: usize = 4;

pub(crate) enum Undrawn {
    Stopped(String),
    Changing,
}

impl From<Undrawn> for String {
    fn from(undrawn: Undrawn) -> Self {
        match undrawn {
            Undrawn::Stopped(error) => error,
            Undrawn::Changing => {
                "The Table was replaced while the Chart was read. Try again.".into()
            }
        }
    }
}

impl From<Undrawn> for Failure {
    fn from(undrawn: Undrawn) -> Self {
        let code = match undrawn {
            Undrawn::Stopped(_) => "stopped",
            Undrawn::Changing => "conflict",
        };
        Self::new(code, String::from(undrawn))
    }
}

pub(crate) enum Settled<D> {
    Now(Box<Chart>),
    OverTime(Box<OverTime>, D),
}

impl Settled<Chart> {
    pub(crate) fn chart(self) -> Chart {
        match self {
            Self::Now(chart) => *chart,
            Self::OverTime(_, chart) => chart,
        }
    }
}

impl LiquidWorkspace {
    pub(crate) fn settled<T, D, R, E: From<Undrawn>>(
        &self,
        read: impl Fn(&mut Inner) -> Result<Option<(T, ChartRead)>, E>,
        draw: impl Fn(&OverTime) -> D,
        done: impl FnOnce(&mut Inner, T, Settled<D>) -> Result<R, E>,
    ) -> Result<Option<R>, E> {
        for _ in 0..TRIES {
            let mut inner = self.state().map_err(Undrawn::Stopped)?;
            let (beside, plan) = match read(&mut inner).transpose() {
                Some(Ok((beside, ChartRead::OverTime(plan)))) => (beside, plan),
                Some(Ok((beside, ChartRead::Drawn(chart)))) => {
                    let read = done(&mut inner, beside, Settled::Now(chart));
                    inner.release_unfollowed();
                    return read.map(Some);
                }
                Some(Err(refused)) => {
                    inner.release_unfollowed();
                    return Err(refused);
                }
                None => {
                    inner.release_unfollowed();
                    return Ok(None);
                }
            };
            drop(inner);
            let drawn = draw(&plan);
            let mut inner = self.state().map_err(Undrawn::Stopped)?;
            if inner.workspace.accepts(&plan) {
                let read = done(&mut inner, beside, Settled::OverTime(plan, drawn));
                inner.release_unfollowed();
                return read.map(Some);
            }
        }
        let mut inner = self.state().map_err(Undrawn::Stopped)?;
        inner.release_unfollowed();
        Err(Undrawn::Changing.into())
    }

    pub(crate) fn drawn<T, E: From<Undrawn>>(
        &self,
        read: impl Fn(&mut Inner) -> Result<Option<(T, ChartRead)>, E>,
    ) -> Result<Option<(T, Chart)>, E> {
        self.settled(read, OverTime::draw, |_, beside, settled| {
            Ok((beside, settled.chart()))
        })
    }

    pub(crate) fn hold_zone(&self, offsets: &[BridgeZoneOffset]) -> Result<(), String> {
        let offsets = offsets.iter().map(|offset| (offset.from, offset.seconds));
        self.state()?
            .workspace
            .set_zone(Zone::new(offsets.collect()));
        Ok(())
    }
}
