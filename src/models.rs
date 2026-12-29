use flate2::read::GzDecoder;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const HF_BASE_URL: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LanguageOption {
    pub code: &'static str,
    pub label: &'static str,
    /// Model filename without `.tzf.gz`
    pub pack: &'static str,
}

impl std::fmt::Display for LanguageOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.label)
    }
}

pub const LANGUAGES: &[LanguageOption] = &[
    LanguageOption { code: "en", label: "English", pack: "en-es-it-pt" },
    LanguageOption { code: "es", label: "Spanish", pack: "en-es-it-pt" },
    LanguageOption { code: "it", label: "Italian", pack: "en-es-it-pt" },
    LanguageOption { code: "pt", label: "Portuguese", pack: "en-es-it-pt" },
    LanguageOption { code: "fr", label: "French", pack: "fr-de" },
    LanguageOption { code: "de", label: "German", pack: "fr-de" },
    LanguageOption { code: "ru", label: "Russian", pack: "en-ru-uk" },
    LanguageOption { code: "uk", label: "Ukrainian", pack: "en-ru-uk" },
    LanguageOption { code: "ja", label: "Japanese", pack: "ja" },
    LanguageOption { code: "ko", label: "Korean", pack: "ko" },
    LanguageOption { code: "zh", label: "Chinese", pack: "zh" },
    LanguageOption { code: "nl", label: "Dutch", pack: "nl-sv-no-da-is-af" },
    LanguageOption { code: "sv", label: "Swedish", pack: "nl-sv-no-da-is-af" },
    LanguageOption { code: "pl", label: "Polish", pack: "pl-cs-sk" },
    LanguageOption { code: "tr", label: "Turkish", pack: "tr-az" },
    LanguageOption { code: "ar", label: "Arabic", pack: "ar" },
    LanguageOption { code: "hi", label: "Hindi", pack: "hi-mr-ur" },
];

pub fn default_language() -> LanguageOption {
    LANGUAGES[0]
}

pub fn models_dir() -> PathBuf {
    let dir = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("tinynotes")
        .join("models");
    let _ = fs::create_dir_all(&dir);
    dir
}

#[derive(Clone)]
pub enum ModelLoadEvent {
    Progress {
        label: String,
        downloaded: u64,
        total: Option<u64>,
    },
    Loading {
        pack: String,
    },
    Ready {
        pack: String,
        models: Arc<tinyasr::Models>,
    },
    Error(String),
}

impl std::fmt::Debug for ModelLoadEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Progress {
                label,
                downloaded,
                total,
            } => f
                .debug_struct("Progress")
                .field("label", label)
                .field("downloaded", downloaded)
                .field("total", total)
                .finish(),
            Self::Loading { pack } => f.debug_struct("Loading").field("pack", pack).finish(),
            Self::Ready { pack, .. } => f.debug_struct("Ready").field("pack", pack).finish(),
            Self::Error(e) => f.debug_tuple("Error").field(e).finish(),
        }
    }
}

pub async fn ensure_and_load_pack<F>(pack: &'static str, mut on_event: F)
where
    F: FnMut(ModelLoadEvent) + Send,
{
    let dir = models_dir();
    let vad_path = dir.join("silero_vad.onnx");
    let para_path = dir.join("tinypar.tpar");
    let asr_path = dir.join(format!("{pack}.tzf"));

    let client = match reqwest::Client::builder()
        .user_agent("tinynotes/0.1")
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            on_event(ModelLoadEvent::Error(format!("HTTP client error: {e}")));
            return;
        }
    };

    let files_to_check = [
        ("silero_vad.onnx.gz", vad_path.clone(), "Voice Activity Detector"),
        ("tinypar.tpar.gz", para_path.clone(), "Paragraph Formatter"),
    ];

    for (remote_name, local_path, friendly) in files_to_check {
        if !is_valid_cached(&local_path) {
            if let Err(e) = download_and_decompress(
                &client,
                remote_name,
                &local_path,
                friendly,
                &mut on_event,
            )
            .await
            {
                on_event(ModelLoadEvent::Error(e));
                return;
            }
        }
    }

    if !is_valid_cached(&asr_path) {
        let remote_name = format!("{pack}.tzf.gz");
        let friendly = format!("TinyASR ({pack})");
        if let Err(e) = download_and_decompress(
            &client,
            &remote_name,
            &asr_path,
            &friendly,
            &mut on_event,
        )
        .await
        {
            on_event(ModelLoadEvent::Error(e));
            return;
        }
    }

    on_event(ModelLoadEvent::Loading {
        pack: pack.to_string(),
    });

    let load_result = tokio::task::spawn_blocking(move || -> Result<Arc<tinyasr::Models>, String> {
        let asr_bytes = fs::read(&asr_path)
            .map_err(|e| format!("Failed to read ASR model file: {e}"))?;
        let vad_bytes = fs::read(&vad_path)
            .map_err(|e| format!("Failed to read VAD model file: {e}"))?;

        let mut models = tinyasr::Models::load(tinyasr::Files {
            asr: &asr_bytes,
            vad: &vad_bytes,
        })
        .map_err(|e| format!("Failed to load TinyASR model: {e}"))?;

        drop(asr_bytes);
        drop(vad_bytes);

        if is_valid_cached(&para_path) {
            if let Ok(para_bytes) = fs::read(&para_path) {
                let _ = models.set_para(Some(&para_bytes));
            }
        }

        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 4))
            .unwrap_or(2);
        models.set_threads(threads);

        Ok(Arc::new(models))
    })
    .await;

    match load_result {
        Ok(Ok(models)) => on_event(ModelLoadEvent::Ready {
            pack: pack.to_string(),
            models,
        }),
        Ok(Err(e)) => on_event(ModelLoadEvent::Error(e)),
        Err(e) => on_event(ModelLoadEvent::Error(format!("Model loader task failed: {e}"))),
    }
}

fn is_valid_cached(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.len() > 1024).unwrap_or(false)
}

async fn download_and_decompress<F>(
    client: &reqwest::Client,
    remote_name: &str,
    dest_path: &Path,
    friendly: &str,
    on_event: &mut F,
) -> Result<(), String>
where
    F: FnMut(ModelLoadEvent),
{
    let url = format!("{HF_BASE_URL}/{remote_name}");
    on_event(ModelLoadEvent::Progress {
        label: format!("Downloading {friendly}..."),
        downloaded: 0,
        total: None,
    });

    let mut resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Download failed for {friendly}: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Failed to download {friendly}: HTTP {}",
            resp.status()
        ));
    }

    let total = resp.content_length();
    let gz_tmp = dest_path.with_extension("gz.tmp");
    let mut out = File::create(&gz_tmp)
        .map_err(|e| format!("Cannot create temporary file: {e}"))?;

    let mut downloaded: u64 = 0;
    let mut last_reported: u64 = 0;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Network error while downloading {friendly}: {e}"))?
    {
        out.write_all(&chunk)
            .map_err(|e| format!("Disk write error: {e}"))?;
        downloaded += chunk.len() as u64;

        if downloaded.saturating_sub(last_reported) >= 128 * 1024 || total == Some(downloaded) {
            last_reported = downloaded;
            on_event(ModelLoadEvent::Progress {
                label: format!("Downloading {friendly}..."),
                downloaded,
                total,
            });
        }
    }
    out.flush().map_err(|e| format!("Flush error: {e}"))?;
    drop(out);

    on_event(ModelLoadEvent::Progress {
        label: format!("Extracting {friendly}..."),
        downloaded,
        total,
    });

    let dest_owned = dest_path.to_path_buf();
    let gz_tmp_owned = gz_tmp.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let gz_file =
            File::open(&gz_tmp_owned).map_err(|e| format!("Cannot open downloaded archive: {e}"))?;
        let mut decoder = GzDecoder::new(gz_file);
        let raw_tmp = dest_owned.with_extension("raw.tmp");
        let mut raw_out =
            File::create(&raw_tmp).map_err(|e| format!("Cannot create model file: {e}"))?;
        io::copy(&mut decoder, &mut raw_out)
            .map_err(|e| format!("Decompression error: {e}"))?;
        raw_out.flush().map_err(|e| format!("Flush error: {e}"))?;
        drop(raw_out);

        fs::rename(&raw_tmp, &dest_owned).map_err(|e| format!("Rename error: {e}"))?;
        let _ = fs::remove_file(&gz_tmp_owned);
        Ok(())
    })
    .await
    .map_err(|e| format!("Decompression task failed: {e}"))??;

    Ok(())
}
