use crate::stt::{SttEvent, WorkerCommand};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, SizedSample, StreamConfig};
use std::sync::mpsc as std_mpsc;
use std::thread;
use tokio::sync::mpsc as tokio_mpsc;

pub const TARGET_SAMPLE_RATE: u32 = 16_000;
/// 40 ms of 16 kHz audio (matches tinyasr's internal frame size of 640 samples)
const CHUNK_SAMPLES: usize = 640;

pub struct AudioCapture {
    stop_tx: Option<std_mpsc::Sender<()>>,
    pub device_name: String,
}

impl AudioCapture {
    pub fn start(
        audio_tx: std_mpsc::SyncSender<WorkerCommand>,
        event_tx: tokio_mpsc::UnboundedSender<SttEvent>,
    ) -> Result<Self, String> {
        let (init_tx, init_rx) = std_mpsc::channel::<Result<String, String>>();
        let (stop_tx, stop_rx) = std_mpsc::channel::<()>();

        thread::Builder::new()
            .name("tinynotes-audio".into())
            .spawn(move || {
                let host = cpal::default_host();
                let Some(device) = host.default_input_device() else {
                    let _ = init_tx.send(Err(
                        "No microphone found. Please connect an audio input device.".into(),
                    ));
                    return;
                };

                let device_name = device
                    .description()
                    .map(|d| d.name().to_string())
                    .unwrap_or_else(|_| "Default Microphone".to_string());

                let supported_config = match device.default_input_config() {
                    Ok(cfg) => cfg,
                    Err(e) => {
                        let _ = init_tx.send(Err(format!(
                            "Could not read microphone configuration: {e}"
                        )));
                        return;
                    }
                };

                let sample_format = supported_config.sample_format();
                let config: StreamConfig = supported_config.into();
                let channels = config.channels as usize;
                let src_rate = config.sample_rate;

                let stream_result = match sample_format {
                    SampleFormat::F32 => build_stream::<f32>(
                        &device, config, channels, src_rate, audio_tx, event_tx,
                    ),
                    SampleFormat::I16 => build_stream::<i16>(
                        &device, config, channels, src_rate, audio_tx, event_tx,
                    ),
                    SampleFormat::U16 => build_stream::<u16>(
                        &device, config, channels, src_rate, audio_tx, event_tx,
                    ),
                    SampleFormat::I32 => build_stream::<i32>(
                        &device, config, channels, src_rate, audio_tx, event_tx,
                    ),
                    SampleFormat::U32 => build_stream::<u32>(
                        &device, config, channels, src_rate, audio_tx, event_tx,
                    ),
                    SampleFormat::I8 => build_stream::<i8>(
                        &device, config, channels, src_rate, audio_tx, event_tx,
                    ),
                    SampleFormat::U8 => build_stream::<u8>(
                        &device, config, channels, src_rate, audio_tx, event_tx,
                    ),
                    SampleFormat::F64 => build_stream::<f64>(
                        &device, config, channels, src_rate, audio_tx, event_tx,
                    ),
                    other => Err(format!("Unsupported microphone sample format: {other:?}")),
                };

                let stream = match stream_result {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = init_tx.send(Err(e));
                        return;
                    }
                };

                if let Err(e) = stream.play() {
                    let _ = init_tx.send(Err(format!("Failed to start microphone stream: {e}")));
                    return;
                }

                let _ = init_tx.send(Ok(device_name));
                // Keep stream alive until stop signal is received or dropped
                let _ = stop_rx.recv();
                drop(stream);
            })
            .map_err(|e| format!("Failed to spawn audio thread: {e}"))?;

        let device_name = init_rx
            .recv()
            .map_err(|_| "Audio thread exited unexpectedly".to_string())??;

        Ok(Self {
            stop_tx: Some(stop_tx),
            device_name,
        })
    }

    pub fn stop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

fn build_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    channels: usize,
    src_rate: u32,
    audio_tx: std_mpsc::SyncSender<WorkerCommand>,
    event_tx: tokio_mpsc::UnboundedSender<SttEvent>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: cpal::FromSample<T>,
{
    let mut resampler = LinearResampler::new(src_rate, TARGET_SAMPLE_RATE);
    let mut out_buf: Vec<f32> = Vec::with_capacity(CHUNK_SAMPLES * 2);
    let mut mono_buf: Vec<f32> = Vec::with_capacity(2048);
    let err_tx = event_tx.clone();

    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                if channels == 0 || data.is_empty() {
                    return;
                }

                mono_buf.clear();
                if channels == 1 {
                    mono_buf.extend(data.iter().map(|&s| s.to_sample::<f32>()));
                } else {
                    let inv = 1.0 / channels as f32;
                    for frame in data.chunks_exact(channels) {
                        let mut sum = 0.0f32;
                        for &s in frame {
                            sum += s.to_sample::<f32>();
                        }
                        mono_buf.push(sum * inv);
                    }
                }

                resampler.process(&mono_buf, &mut out_buf);

                while out_buf.len() >= CHUNK_SAMPLES {
                    let chunk: Vec<f32> = out_buf.drain(..CHUNK_SAMPLES).collect();
                    let rms = compute_level(&chunk);
                    let _ = event_tx.send(SttEvent::Level(rms));
                    let _ = audio_tx.try_send(WorkerCommand::Audio(chunk));
                }
            },
            move |err| {
                let _ = err_tx.send(SttEvent::Error(format!("Audio stream error: {err}")));
            },
            None,
        )
        .map_err(|e| format!("Failed to open microphone stream: {e}"))
}

fn compute_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|&s| s * s).sum();
    let rms = (sum_sq / samples.len() as f32).sqrt();
    // Apply gentle perceptual curve so normal speech reaches 0.25..0.95
    (rms * 5.5).powf(0.75).clamp(0.0, 1.0)
}

/// Lightweight stateful linear resampler from arbitrary capture sample rate to 16 kHz.
pub struct LinearResampler {
    step: f64,
    pos: f64,
    last_sample: f32,
    has_last: bool,
}

impl LinearResampler {
    pub fn new(src_rate: u32, dst_rate: u32) -> Self {
        let step = if dst_rate == 0 {
            1.0
        } else {
            src_rate as f64 / dst_rate as f64
        };
        Self {
            step,
            pos: 0.0,
            last_sample: 0.0,
            has_last: false,
        }
    }

    pub fn process(&mut self, input: &[f32], output: &mut Vec<f32>) {
        if input.is_empty() {
            return;
        }
        if (self.step - 1.0).abs() < 1e-6 {
            output.extend_from_slice(input);
            self.last_sample = *input.last().unwrap_or(&0.0);
            self.has_last = true;
            return;
        }

        let len = input.len() as f64;
        while self.pos < len {
            let idx = self.pos.floor() as isize;
            let frac = (self.pos - idx as f64) as f32;

            let s0 = if idx < 0 {
                if self.has_last {
                    self.last_sample
                } else {
                    input[0]
                }
            } else {
                input[idx as usize]
            };

            let next_idx = idx + 1;
            let s1 = if next_idx < 0 {
                s0
            } else if (next_idx as usize) < input.len() {
                input[next_idx as usize]
            } else {
                break;
            };

            output.push(s0 + (s1 - s0) * frac);
            self.pos += self.step;
        }

        self.pos -= len;
        self.last_sample = *input.last().unwrap_or(&0.0);
        self.has_last = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_48k_to_16k_accurately() {
        let mut r = LinearResampler::new(48_000, 16_000);
        let input: Vec<f32> = (0..4800)
            .map(|i| (i as f32 / 48_000.0 * 440.0 * std::f32::consts::TAU).sin())
            .collect();
        let mut out = Vec::new();
        // Process in uneven chunks to test continuity across boundaries
        for chunk in input.chunks(512) {
            r.process(chunk, &mut out);
        }
        // 4800 samples at 48kHz = 0.1s = ~1600 samples at 16kHz
        assert!((out.len() as isize - 1600).abs() <= 2, "got {} samples", out.len());
    }

    #[test]
    fn passthrough_16k_is_exact() {
        let mut r = LinearResampler::new(16_000, 16_000);
        let input = vec![0.1, -0.2, 0.3, -0.4];
        let mut out = Vec::new();
        r.process(&input, &mut out);
        assert_eq!(out, input);
    }
}
