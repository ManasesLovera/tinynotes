use std::sync::mpsc as std_mpsc;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Instant;
use tokio::sync::mpsc as tokio_mpsc;

#[derive(Debug, Clone)]
pub enum SttEvent {
    Partial { open: String, tail: String },
    Commit(String),
    Replace(String),
    Level(f32),
    Error(String),
    Finished,
}

pub enum WorkerCommand {
    Audio(Vec<f32>),
    Stop,
}

pub struct SttWorkerHandle {
    cmd_tx: Option<std_mpsc::SyncSender<WorkerCommand>>,
    join: Option<JoinHandle<()>>,
}

impl SttWorkerHandle {
    pub fn start(
        models: Arc<tinyasr::Models>,
        lang: String,
        event_tx: tokio_mpsc::UnboundedSender<SttEvent>,
    ) -> Result<(Self, std_mpsc::SyncSender<WorkerCommand>), String> {
        // Bounded channel (~5 seconds of 40ms frames) so audio callback never blocks or balloons RAM
        let (cmd_tx, cmd_rx) = std_mpsc::sync_channel::<WorkerCommand>(128);
        let audio_tx = cmd_tx.clone();

        let join = thread::Builder::new()
            .name("tinyasr-stt".into())
            .spawn(move || {
                run_stt_loop(models, &lang, cmd_rx, event_tx);
            })
            .map_err(|e| format!("Failed to spawn TinyASR worker thread: {e}"))?;

        Ok((
            Self {
                cmd_tx: Some(cmd_tx),
                join: Some(join),
            },
            audio_tx,
        ))
    }

    pub fn stop(&mut self) {
        if let Some(tx) = self.cmd_tx.take() {
            let _ = tx.send(WorkerCommand::Stop);
        }
        // Let the worker finish asynchronously; dropping JoinHandle detaches cleanly while
        // final events still arrive over event_tx.
        let _ = self.join.take();
    }
}

impl Drop for SttWorkerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.cmd_tx.take() {
            let _ = tx.try_send(WorkerCommand::Stop);
        }
    }
}

fn run_stt_loop(
    models: Arc<tinyasr::Models>,
    lang: &str,
    cmd_rx: std_mpsc::Receiver<WorkerCommand>,
    event_tx: tokio_mpsc::UnboundedSender<SttEvent>,
) {
    let t0 = Instant::now();
    let opts = tinyasr::Options {
        clock: Some(Box::new(move || t0.elapsed().as_secs_f64())),
        ..Default::default()
    };

    let mut session = tinyasr::Session::new(&models, &[lang], opts);

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            WorkerCommand::Audio(samples) => {
                if samples.is_empty() {
                    continue;
                }
                let events = session.push(&samples);
                emit_tinyasr_events(events, &event_tx);
            }
            WorkerCommand::Stop => {
                // Drain any remaining audio already queued before Stop
                while let Ok(WorkerCommand::Audio(samples)) = cmd_rx.try_recv() {
                    if !samples.is_empty() {
                        let events = session.push(&samples);
                        emit_tinyasr_events(events, &event_tx);
                    }
                }
                let final_events = session.finish();
                emit_tinyasr_events(final_events, &event_tx);
                let _ = event_tx.send(SttEvent::Finished);
                return;
            }
        }
    }

    // Channel closed unexpectedly — still flush cleanly
    let final_events = session.finish();
    emit_tinyasr_events(final_events, &event_tx);
    let _ = event_tx.send(SttEvent::Finished);
}

fn emit_tinyasr_events(
    events: Vec<tinyasr::Event>,
    event_tx: &tokio_mpsc::UnboundedSender<SttEvent>,
) {
    for ev in events {
        match ev {
            tinyasr::Event::Commit(words) => {
                let text = format_words(&words);
                if !text.is_empty() {
                    let _ = event_tx.send(SttEvent::Commit(text));
                }
            }
            tinyasr::Event::Replace(words) => {
                let text = format_words(&words);
                let _ = event_tx.send(SttEvent::Replace(text));
            }
            tinyasr::Event::Partial { open, tail } => {
                let open_text = format_words(&open);
                let tail_text = format_words(&tail);
                let _ = event_tx.send(SttEvent::Partial {
                    open: open_text,
                    tail: tail_text,
                });
            }
            tinyasr::Event::Language(_) | tinyasr::Event::Eou { .. } => {}
        }
    }
}

/// Joins TinyASR `Word` tokens into natural readable text, respecting `Word::join`
/// (e.g., CJK characters / Khmer syllables) and paragraph/line breaks (`\n`, `\n\n`) from `tinypar`.
pub fn format_words(words: &[tinyasr::Word]) -> String {
    let mut out = String::new();
    for w in words {
        if w.text == "\n" || w.text == "\n\n" {
            // Trim trailing spaces before a newline break
            while out.ends_with(' ') {
                out.pop();
            }
            out.push_str(&w.text);
            continue;
        }
        if w.text.is_empty() {
            continue;
        }
        let needs_space = !out.is_empty()
            && !out.ends_with('\n')
            && !out.ends_with(' ')
            && !w.join;
        if needs_space {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
    out
}

/// Joins two dictation chunks cleanly with a space when appropriate.
pub fn append_segment(existing: &mut String, segment: &str) {
    if segment.is_empty() {
        return;
    }
    if !existing.is_empty()
        && !existing.ends_with('\n')
        && !existing.ends_with(' ')
        && !segment.starts_with('\n')
        && !segment.starts_with(' ')
    {
        existing.push(' ');
    }
    existing.push_str(segment);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, join: bool) -> tinyasr::Word {
        tinyasr::Word {
            text: text.to_string(),
            start: 0.0,
            end: 0.1,
            join,
        }
    }

    #[test]
    fn formats_english_and_paragraphs() {
        let words = vec![
            w("Hello,", false),
            w("world.", false),
            w("\n\n", false),
            w("Second", false),
            w("paragraph.", false),
        ];
        assert_eq!(format_words(&words), "Hello, world.\n\nSecond paragraph.");
    }

    #[test]
    fn respects_join_flag_for_cjk() {
        let words = vec![w("你", false), w("好", true), w("世", true), w("界", true)];
        assert_eq!(format_words(&words), "你好世界");
    }

    #[test]
    fn appends_segments_cleanly() {
        let mut s = String::from("First sentence.");
        append_segment(&mut s, "Second sentence.");
        assert_eq!(s, "First sentence. Second sentence.");

        let mut p = String::from("Header:\n");
        append_segment(&mut p, "Dictated line.");
        assert_eq!(p, "Header:\nDictated line.");
    }
}
