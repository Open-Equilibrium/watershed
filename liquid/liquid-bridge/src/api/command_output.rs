use meta_harness_core::remote::Stream;
use meta_harness_core::{CommandOutputFrame, CommandOutputKind, ItemId};

use crate::api::session::{AgentSession, RUNTIME};
use crate::frb_generated::StreamSink;
use crate::screen::{Color, TerminalPen, Screen};
use crate::state::locked;
use crate::stream::{Items, attach_results, follow_items};

const STORED: usize = 128 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeOutputStyle {
    pub start: i64,
    pub foreground: Option<i64>,
    pub background: Option<i64>,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub inverse: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCommandOutput {
    pub text: String,
    pub styles: Vec<BridgeOutputStyle>,
    pub first_line: i64,
    pub truncated: bool,
    pub running: bool,
}

pub(crate) struct Output {
    screen: Screen,
    truncated: bool,
}

impl Output {
    pub(crate) fn new() -> Self {
        Self {
            screen: Screen::default(),
            truncated: false,
        }
    }

    pub(crate) fn take(&mut self, frame: &CommandOutputFrame) -> BridgeCommandOutput {
        if frame.kind == CommandOutputKind::Replace {
            *self = Self::new();
        }
        self.screen.feed(&frame.text);
        self.truncated |= frame.truncated;
        let shown = self.screen.shown();
        BridgeCommandOutput {
            text: shown.text,
            styles: shown
                .styles
                .into_iter()
                .map(|(start, pen)| style(start, pen))
                .collect(),
            first_line: shown.first_line as i64,
            truncated: self.truncated || self.screen.cut(),
            running: frame.running,
        }
    }
}

#[flutter_rust_bridge::frb(sync)]
pub fn stored_output(text: String) -> BridgeCommandOutput {
    let text = text.trim_end();
    let from = text.ceil_char_boundary(text.len().saturating_sub(STORED));
    let line = if from == 0 {
        0
    } else {
        text[from..].find('\n').map_or(from, |at| from + at + 1)
    };
    Output::new().take(&CommandOutputFrame {
        kind: CommandOutputKind::Replace,
        text: text[line..].to_owned(),
        truncated: from > 0,
        running: false,
    })
}

fn style(start: usize, pen: TerminalPen) -> BridgeOutputStyle {
    BridgeOutputStyle {
        start: start as i64,
        foreground: color(pen.foreground),
        background: color(pen.background),
        bold: pen.bold,
        dim: pen.dim,
        italic: pen.italic,
        underline: pen.underline,
        strike: pen.strike,
        inverse: pen.inverse,
    }
}

fn color(color: Color) -> Option<i64> {
    match color {
        Color::Default => None,
        Color::Palette(index) => Some(index.into()),
        Color::Rgb(red, green, blue) => Some(u32::from_be_bytes([0xff, red, green, blue]).into()),
    }
}

impl Items<CommandOutputFrame> for Stream<CommandOutputFrame> {
    async fn next(&mut self) -> Result<Option<CommandOutputFrame>, String> {
        self.recv().await
    }
}

impl AgentSession {
    pub fn command_output(
        &self,
        view: i64,
        item: i64,
        sink: StreamSink<BridgeCommandOutput>,
    ) -> Result<(), String> {
        let item = ItemId(u64::try_from(item).map_err(|error| error.to_string())?);
        let mut ended = locked(&self.views)
            .entry(view)
            .or_default()
            .generation
            .replace();
        let thread = self.thread.clone();
        attach_results(sink, move |mut deliver| {
            RUNTIME.spawn(async move {
                let mut output = Output::new();
                follow_items(
                    &mut ended,
                    || thread.command_output(item),
                    |frame| deliver(frame.map(|frame| output.take(&frame))),
                )
                .await;
            });
            Ok(())
        })
    }

    pub fn command_output_stop(&self, view: i64) {
        if let Some(view) = locked(&self.views).remove(&view) {
            view.generation.stop();
        }
    }
}
