use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use scrybe_core::asr::ModelPackSpec;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{info, warn};
use uuid::Uuid;

use crate::types::ModelLanguage;

pub const CATALOG_ORIGIN: &str = "https://models.jerod.me";
pub const TRANSCRIPTION_POINTER_URL: &str = "https://models.jerod.me/transcription/latest.json";

const POINTER_LIMIT: usize = 16 * 1024;
const CATALOG_LIMIT: usize = 4 * 1024 * 1024;
const BUFFER_SIZE: usize = 64 * 1024;
const MAX_ATTEMPTS: u32 = 3;
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(60);
const INSTALL_MANIFEST_FILENAME: &str = ".install-manifest.json";
const CURRENT_POINTER_FILENAME: &str = "current.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelPackProgress {
    Checking,
    Downloading {
        model_name: String,
        downloaded_bytes: u64,
        total_bytes: u64,
        completed_files: u32,
        total_files: u32,
    },
    Installing {
        model_name: String,
        processed_bytes: u64,
        total_bytes: u64,
        completed_files: u32,
        total_files: u32,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum ModelStoreError {
    #[error("invalid transcription catalog: {0}")]
    InvalidCatalog(String),
    #[error("checksum mismatch for {item}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        item: String,
        expected: String,
        actual: String,
    },
    #[error("size mismatch for {item}: expected {expected} bytes, got {actual}")]
    SizeMismatch {
        item: String,
        expected: u64,
        actual: u64,
    },
    #[error("no default {0} transcription model found in catalog")]
    PackUnavailable(&'static str),
    #[error("model download request failed: {0}")]
    Http(String),
    #[error("unexpected HTTP status {0} while fetching {1}")]
    HttpStatus(u16, String),
    #[error("decompression failed for {file}: {source}")]
    Decompression {
        file: String,
        #[source]
        source: std::io::Error,
    },
    #[error("downloaded model pack failed validation: {0}")]
    InvalidPack(String),
    #[error("model store filesystem error: {0}")]
    Io(#[from] std::io::Error),
}

impl ModelStoreError {
    fn retryable(&self) -> bool {
        match self {
            Self::Http(_) => true,
            Self::HttpStatus(status, _) => matches!(status, 408 | 429 | 500 | 502 | 503 | 504),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CatalogPointer {
    pub catalog_url: String,
    pub sha256: String,
}

impl CatalogPointer {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ModelStoreError> {
        if bytes.len() > POINTER_LIMIT {
            return Err(ModelStoreError::InvalidCatalog(
                "catalog pointer exceeds size limit".into(),
            ));
        }
        let pointer: Self = serde_json::from_slice(bytes)
            .map_err(|err| ModelStoreError::InvalidCatalog(err.to_string()))?;
        let sha256 = validate_sha256(&pointer.sha256)?;
        let expected_url = format!("{CATALOG_ORIGIN}/snapshots/{sha256}/catalog.json");
        if pointer.catalog_url != expected_url {
            return Err(ModelStoreError::InvalidCatalog(format!(
                "unexpected catalog_url {}",
                pointer.catalog_url
            )));
        }
        Ok(Self {
            catalog_url: pointer.catalog_url,
            sha256,
        })
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, Deserialize)]
pub struct CatalogStreamingDefaults {
    pub recommended_chunk_ms: u32,
    pub recommended_prime_silence_ms: u32,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Deserialize)]
pub struct CatalogSelectionMetadata {
    pub tier: String,
    pub default_for_language: bool,
    pub min_ram_mb: u32,
    pub recommended_threads: i32,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Deserialize)]
pub struct CatalogArtifact {
    pub role: String,
    pub filename: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    pub decompressed_size: u64,
    pub decompressed_sha256: String,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Deserialize)]
pub struct CatalogPack {
    pub id: String,
    pub name: String,
    pub language: String,
    pub version: String,
    pub engine: String,
    pub architecture: String,
    #[serde(default)]
    pub model_type: Option<String>,
    pub sample_rate: u32,
    pub feature_dim: i32,
    pub streaming: CatalogStreamingDefaults,
    pub selection: CatalogSelectionMetadata,
    pub files: Vec<CatalogArtifact>,
}

impl CatalogPack {
    pub fn fingerprint(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.id.as_bytes());
        hasher.update(b"\0");
        hasher.update(self.version.as_bytes());
        hasher.update(b"\0");
        let mut files: Vec<&CatalogArtifact> = self.files.iter().collect();
        files.sort_by(|a, b| a.filename.cmp(&b.filename));
        for file in files {
            hasher.update(file.filename.as_bytes());
            hasher.update(b":");
            hasher.update(file.decompressed_sha256.as_bytes());
            hasher.update(b"\n");
        }
        hex_encode(&hasher.finalize())[..12].to_owned()
    }

    pub fn install_dir_name(&self) -> String {
        let id = sanitize_dir_segment(&self.id);
        let version = sanitize_dir_segment(&self.version);
        format!("{id}-{version}-{}", self.fingerprint())
    }
}

#[derive(Clone, Debug)]
pub struct TranscriptionCatalog {
    pub sha256: String,
    pub models: Vec<CatalogPack>,
    bytes: Vec<u8>,
}

#[derive(Deserialize)]
struct WireCatalog {
    schema_version: u32,
    kind: String,
    models: Vec<CatalogPack>,
}

impl TranscriptionCatalog {
    pub fn from_bytes(bytes: &[u8], expected_sha256: &str) -> Result<Self, ModelStoreError> {
        if bytes.len() > CATALOG_LIMIT {
            return Err(ModelStoreError::InvalidCatalog(
                "catalog snapshot exceeds size limit".into(),
            ));
        }
        let expected = validate_sha256(expected_sha256)?;
        let actual = sha256_hex(bytes);
        if actual != expected {
            return Err(ModelStoreError::ChecksumMismatch {
                item: "catalog.json".into(),
                expected,
                actual,
            });
        }
        let mut wire: WireCatalog = serde_json::from_slice(bytes)
            .map_err(|err| ModelStoreError::InvalidCatalog(err.to_string()))?;
        if wire.schema_version != 1 {
            return Err(ModelStoreError::InvalidCatalog(format!(
                "unsupported schema_version {}",
                wire.schema_version
            )));
        }
        if wire.kind != "transcription" {
            return Err(ModelStoreError::InvalidCatalog(format!(
                "unexpected catalog kind {}",
                wire.kind
            )));
        }
        for pack in &mut wire.models {
            validate_pack(pack)?;
        }
        Ok(Self {
            sha256: actual,
            models: wire.models,
            bytes: bytes.to_vec(),
        })
    }

    pub fn default_pack(&self, language: ModelLanguage) -> Result<&CatalogPack, ModelStoreError> {
        let code = language.code();
        let mut matches = self.models.iter().filter(|pack| {
            pack.engine == "sherpa-onnx"
                && pack.language == code
                && pack.selection.default_for_language
        });
        let Some(first) = matches.next() else {
            return Err(ModelStoreError::PackUnavailable(code));
        };
        if matches.next().is_some() {
            return Err(ModelStoreError::InvalidCatalog(format!(
                "multiple default packs for language {code}"
            )));
        }
        Ok(first)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledPack {
    pub path: PathBuf,
    pub dir_name: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub language: ModelLanguage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct InstalledFileRecord {
    filename: String,
    decompressed_size: u64,
    decompressed_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct InstallManifest {
    schema_version: u32,
    id: String,
    name: String,
    version: String,
    language: ModelLanguage,
    catalog_sha256: String,
    files: Vec<InstalledFileRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CurrentPackPointer {
    schema_version: u32,
    dir_name: String,
}

#[derive(Clone)]
pub struct ModelStore {
    root: PathBuf,
    client: reqwest::Client,
    install_lock: Arc<Mutex<()>>,
    #[cfg(test)]
    test_origin: Option<String>,
    #[cfg(test)]
    retry_delay: Duration,
}

impl ModelStore {
    pub fn new(root: PathBuf) -> Result<Self, ModelStoreError> {
        ensure_tls_provider();
        let client = build_http_client(true)?;
        Ok(Self {
            root,
            client,
            install_lock: Arc::new(Mutex::new(())),
            #[cfg(test)]
            test_origin: None,
            #[cfg(test)]
            retry_delay: Duration::from_millis(500),
        })
    }

    #[cfg(test)]
    pub(crate) fn with_test_origin(root: PathBuf, origin: impl Into<String>) -> Self {
        ensure_tls_provider();
        let client = build_http_client(false).expect("test HTTP client");
        Self {
            root,
            client,
            install_lock: Arc::new(Mutex::new(())),
            test_origin: Some(origin.into()),
            retry_delay: Duration::from_millis(10),
        }
    }

    pub fn cleanup_staging(&self) {
        let staging = self.staging_dir();
        if staging.is_dir() {
            if let Err(err) = fs::remove_dir_all(&staging) {
                warn!(path = %staging.display(), "failed to clean stale staging dir: {err}");
            }
        }
    }

    pub fn resolve_cached_pack(&self, language: ModelLanguage) -> Option<InstalledPack> {
        let lang_dir = self.language_dir(language);
        let pointer_bytes = fs::read(lang_dir.join(CURRENT_POINTER_FILENAME)).ok()?;
        let pointer: CurrentPackPointer = serde_json::from_slice(&pointer_bytes).ok()?;
        if pointer.schema_version != 1 || !is_safe_filename(&pointer.dir_name) {
            return None;
        }
        let pack_dir = lang_dir.join(&pointer.dir_name);
        let manifest = read_install_manifest(&pack_dir).ok()?;
        if manifest.language != language {
            return None;
        }
        if !verify_installed_sizes(&pack_dir, &manifest) {
            return None;
        }
        ModelPackSpec::detect(&pack_dir).ok()?;
        Some(InstalledPack {
            path: pack_dir,
            dir_name: pointer.dir_name,
            id: manifest.id,
            name: manifest.name,
            version: manifest.version,
            language: manifest.language,
        })
    }

    pub fn list_cached_packs(&self) -> Vec<InstalledPack> {
        [ModelLanguage::En, ModelLanguage::Ru]
            .into_iter()
            .filter_map(|language| self.resolve_cached_pack(language))
            .collect()
    }

    pub fn read_pack_metadata(&self, path: &Path) -> Option<(String, String, String)> {
        let manifest = read_install_manifest(path).ok()?;
        Some((manifest.id, manifest.name, manifest.version))
    }

    pub async fn ensure_latest_pack<F>(
        &self,
        language: ModelLanguage,
        mut on_progress: F,
    ) -> Result<InstalledPack, ModelStoreError>
    where
        F: FnMut(ModelPackProgress),
    {
        on_progress(ModelPackProgress::Checking);
        let catalog = self.fetch_catalog().await?;
        let pack = catalog.default_pack(language)?.clone();
        let target_dir_name = pack.install_dir_name();
        let target_dir = self.language_dir(language).join(&target_dir_name);

        if let Some(existing) = self.resolve_cached_pack(language) {
            if existing.dir_name == target_dir_name
                && verify_installed_pack_hashes(&existing.path, &pack).is_ok()
            {
                return Ok(existing);
            }
        }

        if target_dir.is_dir() && verify_installed_pack_hashes(&target_dir, &pack).is_ok() {
            if ModelPackSpec::detect(&target_dir).is_ok() {
                self.write_current_pointer(language, &target_dir_name)?;
                return Ok(InstalledPack {
                    path: target_dir,
                    dir_name: target_dir_name,
                    id: pack.id,
                    name: pack.name,
                    version: pack.version,
                    language,
                });
            }
        }

        let reuse_sources = self.collect_reusable_files(language);
        let staging_root = self.staging_dir();
        fs::create_dir_all(&staging_root)?;
        let staged_dir = staging_root.join(Uuid::new_v4().to_string());
        fs::create_dir_all(&staged_dir)?;

        let result = self
            .populate_staged_pack(
                &staged_dir,
                &pack,
                &catalog.sha256,
                &reuse_sources,
                &mut on_progress,
            )
            .await;

        if let Err(err) = result {
            let _ = fs::remove_dir_all(&staged_dir);
            return Err(err);
        }

        if let Err(err) = ModelPackSpec::detect(&staged_dir) {
            let _ = fs::remove_dir_all(&staged_dir);
            return Err(ModelStoreError::InvalidPack(err.to_string()));
        }

        let _lock = self.install_lock.lock().unwrap();
        let lang_dir = self.language_dir(language);
        fs::create_dir_all(&lang_dir)?;
        if target_dir.exists() {
            if verify_installed_pack_hashes(&target_dir, &pack).is_ok() {
                let _ = fs::remove_dir_all(&staged_dir);
            } else {
                let _ = fs::remove_dir_all(&target_dir);
                move_dir(&staged_dir, &target_dir)?;
            }
        } else {
            move_dir(&staged_dir, &target_dir)?;
        }

        self.write_current_pointer(language, &target_dir_name)?;

        info!(
            pack_id = %pack.id,
            version = %pack.version,
            language = %language.code(),
            path = %target_dir.display(),
            "installed transcription model pack"
        );

        Ok(InstalledPack {
            path: target_dir,
            dir_name: target_dir_name,
            id: pack.id,
            name: pack.name,
            version: pack.version,
            language,
        })
    }

    pub fn prune_superseded_packs(&self, language: ModelLanguage, keep_dir_name: &str) {
        let lang_dir = self.language_dir(language);
        let Ok(entries) = fs::read_dir(&lang_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name == keep_dir_name {
                continue;
            }
            if let Err(err) = fs::remove_dir_all(&path) {
                warn!(
                    path = %path.display(),
                    "deferred pruning superseded model pack directory: {err}"
                );
            } else {
                info!(path = %path.display(), "pruned superseded model pack directory");
            }
        }
    }

    async fn fetch_catalog(&self) -> Result<TranscriptionCatalog, ModelStoreError> {
        let pointer_bytes = self
            .fetch_bytes_with_retries(TRANSCRIPTION_POINTER_URL, POINTER_LIMIT)
            .await?;
        let pointer = CatalogPointer::from_bytes(&pointer_bytes)?;

        let snapshot_path = self.snapshot_path(&pointer.sha256);
        if let Ok(cached_bytes) = fs::read(&snapshot_path) {
            if let Ok(catalog) = TranscriptionCatalog::from_bytes(&cached_bytes, &pointer.sha256) {
                let _ = self.write_cached_pointer(&pointer_bytes);
                return Ok(catalog);
            }
        }

        let catalog_bytes = self
            .fetch_bytes_with_retries(&pointer.catalog_url, CATALOG_LIMIT)
            .await?;
        let catalog = TranscriptionCatalog::from_bytes(&catalog_bytes, &pointer.sha256)?;

        if let Some(parent) = snapshot_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = write_file_atomic(&snapshot_path, catalog.as_bytes());
        let _ = self.write_cached_pointer(&pointer_bytes);

        Ok(catalog)
    }

    async fn populate_staged_pack<F>(
        &self,
        staged_dir: &Path,
        pack: &CatalogPack,
        catalog_sha256: &str,
        reuse_sources: &HashMap<String, PathBuf>,
        on_progress: &mut F,
    ) -> Result<(), ModelStoreError>
    where
        F: FnMut(ModelPackProgress),
    {
        let mut to_download: Vec<(&CatalogArtifact, PathBuf, PathBuf)> = Vec::new();
        for artifact in &pack.files {
            let dest = staged_dir.join(&artifact.filename);
            let mut reused = false;
            if let Some(source) = reuse_sources.get(&artifact.decompressed_sha256) {
                if copy_and_verify_reused(source, &dest, artifact).is_ok() {
                    reused = true;
                }
            }
            if !reused {
                let compressed_path = dest.with_extension("zst.part");
                to_download.push((artifact, dest, compressed_path));
            }
        }

        if !to_download.is_empty() {
            let total_files = to_download.len() as u32;
            let total_download_bytes: u64 = to_download
                .iter()
                .map(|(artifact, _, _)| artifact.size)
                .sum();
            on_progress(ModelPackProgress::Downloading {
                model_name: pack.name.clone(),
                downloaded_bytes: 0,
                total_bytes: total_download_bytes,
                completed_files: 0,
                total_files,
            });

            let mut completed_download_bytes = 0_u64;
            let mut last_emit = Instant::now();
            for (index, (artifact, _, compressed_path)) in to_download.iter().enumerate() {
                let completed_files = index as u32;
                self.download_compressed_with_retries(artifact, compressed_path, |file_bytes| {
                    let is_complete = file_bytes >= artifact.size;
                    if is_complete || last_emit.elapsed() >= PROGRESS_EMIT_INTERVAL {
                        last_emit = Instant::now();
                        on_progress(ModelPackProgress::Downloading {
                            model_name: pack.name.clone(),
                            downloaded_bytes: completed_download_bytes.saturating_add(file_bytes),
                            total_bytes: total_download_bytes,
                            completed_files,
                            total_files,
                        });
                    }
                })
                .await?;
                completed_download_bytes = completed_download_bytes.saturating_add(artifact.size);
                last_emit = Instant::now();
                on_progress(ModelPackProgress::Downloading {
                    model_name: pack.name.clone(),
                    downloaded_bytes: completed_download_bytes,
                    total_bytes: total_download_bytes,
                    completed_files: completed_files + 1,
                    total_files,
                });
            }

            let total_install_bytes: u64 = to_download
                .iter()
                .map(|(artifact, _, _)| artifact.decompressed_size)
                .sum();
            on_progress(ModelPackProgress::Installing {
                model_name: pack.name.clone(),
                processed_bytes: 0,
                total_bytes: total_install_bytes,
                completed_files: 0,
                total_files,
            });

            let mut completed_install_bytes = 0_u64;
            last_emit = Instant::now();
            for (index, (artifact, dest, compressed_path)) in to_download.iter().enumerate() {
                let completed_files = index as u32;
                let decompress_result =
                    decompress_and_verify(compressed_path, dest, artifact, |file_written| {
                        let is_complete = file_written >= artifact.decompressed_size;
                        if is_complete || last_emit.elapsed() >= PROGRESS_EMIT_INTERVAL {
                            last_emit = Instant::now();
                            on_progress(ModelPackProgress::Installing {
                                model_name: pack.name.clone(),
                                processed_bytes: completed_install_bytes
                                    .saturating_add(file_written),
                                total_bytes: total_install_bytes,
                                completed_files,
                                total_files,
                            });
                        }
                    });
                let _ = fs::remove_file(compressed_path);
                decompress_result?;
                completed_install_bytes =
                    completed_install_bytes.saturating_add(artifact.decompressed_size);
                last_emit = Instant::now();
                on_progress(ModelPackProgress::Installing {
                    model_name: pack.name.clone(),
                    processed_bytes: completed_install_bytes,
                    total_bytes: total_install_bytes,
                    completed_files: completed_files + 1,
                    total_files,
                });
            }
        }

        let records = pack
            .files
            .iter()
            .map(|artifact| InstalledFileRecord {
                filename: artifact.filename.clone(),
                decompressed_size: artifact.decompressed_size,
                decompressed_sha256: artifact.decompressed_sha256.clone(),
            })
            .collect();

        let manifest = InstallManifest {
            schema_version: 1,
            id: pack.id.clone(),
            name: pack.name.clone(),
            version: pack.version.clone(),
            language: parse_language(&pack.language)?,
            catalog_sha256: catalog_sha256.to_owned(),
            files: records,
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|err| ModelStoreError::InvalidCatalog(err.to_string()))?;
        write_file_atomic(&staged_dir.join(INSTALL_MANIFEST_FILENAME), &manifest_bytes)?;
        Ok(())
    }

    async fn download_compressed_with_retries<F>(
        &self,
        artifact: &CatalogArtifact,
        compressed_path: &Path,
        mut on_bytes: F,
    ) -> Result<(), ModelStoreError>
    where
        F: FnMut(u64),
    {
        let mut last_error = None;

        for attempt in 1..=MAX_ATTEMPTS {
            match self
                .download_compressed_once(artifact, compressed_path, &mut on_bytes)
                .await
            {
                Ok(()) => {
                    last_error = None;
                    break;
                }
                Err(err) => {
                    let _ = fs::remove_file(compressed_path);
                    let retryable = err.retryable();
                    last_error = Some(err);
                    if !retryable || attempt == MAX_ATTEMPTS {
                        break;
                    }
                    on_bytes(0);
                    tokio::time::sleep(self.retry_backoff(attempt)).await;
                }
            }
        }

        if let Some(err) = last_error {
            return Err(err);
        }

        Ok(())
    }

    async fn download_compressed_once<F>(
        &self,
        artifact: &CatalogArtifact,
        compressed_path: &Path,
        on_bytes: &mut F,
    ) -> Result<(), ModelStoreError>
    where
        F: FnMut(u64),
    {
        let url = self.rewrite_url(&artifact.url);
        let mut response = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|err| ModelStoreError::Http(format_reqwest_error(err)))?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(ModelStoreError::HttpStatus(
                response.status().as_u16(),
                artifact.filename.clone(),
            ));
        }
        if let Some(len) = response.content_length() {
            if len != artifact.size {
                return Err(ModelStoreError::SizeMismatch {
                    item: artifact.filename.clone(),
                    expected: artifact.size,
                    actual: len,
                });
            }
        }

        let mut file = File::create(compressed_path)?;
        let mut hasher = Sha256::new();
        let mut downloaded = 0_u64;

        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| ModelStoreError::Http(format_reqwest_error(err)))?
        {
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if downloaded > artifact.size {
                return Err(ModelStoreError::SizeMismatch {
                    item: artifact.filename.clone(),
                    expected: artifact.size,
                    actual: downloaded,
                });
            }
            hasher.update(&chunk);
            file.write_all(&chunk)?;
            on_bytes(downloaded);
        }
        file.flush()?;

        if downloaded != artifact.size {
            return Err(ModelStoreError::SizeMismatch {
                item: artifact.filename.clone(),
                expected: artifact.size,
                actual: downloaded,
            });
        }
        let actual_sha = hex_encode(&hasher.finalize());
        if actual_sha != artifact.sha256 {
            return Err(ModelStoreError::ChecksumMismatch {
                item: format!("{} (compressed)", artifact.filename),
                expected: artifact.sha256.clone(),
                actual: actual_sha,
            });
        }
        Ok(())
    }

    async fn fetch_bytes_with_retries(
        &self,
        url: &str,
        limit: usize,
    ) -> Result<Vec<u8>, ModelStoreError> {
        let mut last_error = None;
        for attempt in 1..=MAX_ATTEMPTS {
            match self.fetch_bytes_once(url, limit).await {
                Ok(bytes) => return Ok(bytes),
                Err(err) => {
                    let retryable = err.retryable();
                    last_error = Some(err);
                    if !retryable || attempt == MAX_ATTEMPTS {
                        break;
                    }
                    tokio::time::sleep(self.retry_backoff(attempt)).await;
                }
            }
        }
        Err(last_error.expect("at least one attempt ran"))
    }

    async fn fetch_bytes_once(&self, url: &str, limit: usize) -> Result<Vec<u8>, ModelStoreError> {
        let resolved = self.rewrite_url(url);
        let mut response = self
            .client
            .get(&resolved)
            .header(reqwest::header::CACHE_CONTROL, "no-cache")
            .send()
            .await
            .map_err(|err| ModelStoreError::Http(format_reqwest_error(err)))?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(ModelStoreError::HttpStatus(
                response.status().as_u16(),
                url.to_owned(),
            ));
        }
        if response
            .content_length()
            .is_some_and(|size| size > limit as u64)
        {
            return Err(ModelStoreError::InvalidCatalog(
                "response exceeds size limit".into(),
            ));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| ModelStoreError::Http(format_reqwest_error(err)))?
        {
            if chunk.len() > limit.saturating_sub(bytes.len()) {
                return Err(ModelStoreError::InvalidCatalog(
                    "response exceeds size limit".into(),
                ));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    fn collect_reusable_files(&self, language: ModelLanguage) -> HashMap<String, PathBuf> {
        let mut map = HashMap::new();
        let Some(existing) = self.resolve_cached_pack(language) else {
            return map;
        };
        let Ok(manifest) = read_install_manifest(&existing.path) else {
            return map;
        };
        for record in manifest.files {
            let candidate = existing.path.join(&record.filename);
            if candidate.is_file() {
                map.insert(record.decompressed_sha256, candidate);
            }
        }
        map
    }

    fn write_current_pointer(
        &self,
        language: ModelLanguage,
        dir_name: &str,
    ) -> Result<(), ModelStoreError> {
        let lang_dir = self.language_dir(language);
        fs::create_dir_all(&lang_dir)?;
        let payload = serde_json::to_vec_pretty(&CurrentPackPointer {
            schema_version: 1,
            dir_name: dir_name.to_owned(),
        })
        .map_err(|err| ModelStoreError::InvalidCatalog(err.to_string()))?;
        write_file_atomic(&lang_dir.join(CURRENT_POINTER_FILENAME), &payload)?;
        Ok(())
    }

    fn write_cached_pointer(&self, bytes: &[u8]) -> Result<(), ModelStoreError> {
        let catalog_dir = self.root.join("catalog");
        fs::create_dir_all(&catalog_dir)?;
        write_file_atomic(&catalog_dir.join("latest.json"), bytes)?;
        Ok(())
    }

    fn snapshot_path(&self, sha256: &str) -> PathBuf {
        self.root
            .join("catalog")
            .join("snapshots")
            .join(format!("{sha256}.json"))
    }

    fn language_dir(&self, language: ModelLanguage) -> PathBuf {
        self.root.join("packs").join(language.code())
    }

    fn staging_dir(&self) -> PathBuf {
        self.root.join(".staging")
    }

    fn retry_backoff(&self, attempt: u32) -> Duration {
        #[cfg(test)]
        let base = self.retry_delay;
        #[cfg(not(test))]
        let base = Duration::from_millis(500);
        base.saturating_mul(1_u32 << (attempt.saturating_sub(1)))
    }

    fn rewrite_url(&self, url: &str) -> String {
        #[cfg(test)]
        if let Some(origin) = &self.test_origin {
            return url.replacen(CATALOG_ORIGIN, origin, 1);
        }
        url.to_owned()
    }
}

#[allow(deprecated)]
fn ensure_tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

fn build_http_client(https_only: bool) -> Result<reqwest::Client, ModelStoreError> {
    let user_agent = format!("scrybe/{}", env!("CARGO_PKG_VERSION"));
    reqwest::Client::builder()
        .tls_backend_rustls()
        .https_only(https_only)
        .user_agent(user_agent)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|err| ModelStoreError::Http(format_reqwest_error(err)))
}

fn format_reqwest_error(error: reqwest::Error) -> String {
    use std::error::Error;
    let mut detail = error.to_string();
    let mut source = error.source();
    while let Some(err) = source {
        detail.push_str(": ");
        detail.push_str(&err.to_string());
        source = err.source();
    }
    detail
}

fn validate_pack(pack: &mut CatalogPack) -> Result<(), ModelStoreError> {
    if pack.id.trim().is_empty()
        || pack.name.trim().is_empty()
        || pack.version.trim().is_empty()
        || pack.files.is_empty()
    {
        return Err(ModelStoreError::InvalidCatalog(
            "catalog pack is missing required fields".into(),
        ));
    }
    let mut seen = HashSet::new();
    for file in &mut pack.files {
        if !is_safe_filename(&file.filename) {
            return Err(ModelStoreError::InvalidCatalog(format!(
                "unsafe artifact filename {}",
                file.filename
            )));
        }
        if !seen.insert(file.filename.clone()) {
            return Err(ModelStoreError::InvalidCatalog(format!(
                "duplicate artifact filename {}",
                file.filename
            )));
        }
        file.sha256 = validate_sha256(&file.sha256)?;
        file.decompressed_sha256 = validate_sha256(&file.decompressed_sha256)?;
        let expected_url = format!("{CATALOG_ORIGIN}/objects/sha256/{}.zst", file.sha256);
        if file.url != expected_url {
            return Err(ModelStoreError::InvalidCatalog(format!(
                "unexpected artifact url {} for {}",
                file.url, file.filename
            )));
        }
    }
    Ok(())
}

fn parse_language(code: &str) -> Result<ModelLanguage, ModelStoreError> {
    match code {
        "en" => Ok(ModelLanguage::En),
        "ru" => Ok(ModelLanguage::Ru),
        other => Err(ModelStoreError::InvalidCatalog(format!(
            "unsupported pack language {other}"
        ))),
    }
}

fn is_safe_filename(name: &str) -> bool {
    if name.is_empty() || name.contains('/') || name.contains('\\') {
        return false;
    }
    let mut components = Path::new(name).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

fn sanitize_dir_segment(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "pack".to_owned()
    } else {
        cleaned
    }
}

fn validate_sha256(raw: &str) -> Result<String, ModelStoreError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ModelStoreError::InvalidCatalog(format!(
            "invalid sha256 digest: {raw}"
        )));
    }
    Ok(trimmed)
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(bytes))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn decompress_and_verify<F>(
    compressed_path: &Path,
    dest: &Path,
    artifact: &CatalogArtifact,
    mut on_bytes: F,
) -> Result<(), ModelStoreError>
where
    F: FnMut(u64),
{
    let input = File::open(compressed_path)?;
    let mut decoder =
        zstd::stream::Decoder::new(input).map_err(|source| ModelStoreError::Decompression {
            file: artifact.filename.clone(),
            source,
        })?;
    let mut output = File::create(dest)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0_u8; BUFFER_SIZE];
    let mut written = 0_u64;

    loop {
        let n = decoder
            .read(&mut buf)
            .map_err(|source| ModelStoreError::Decompression {
                file: artifact.filename.clone(),
                source,
            })?;
        if n == 0 {
            break;
        }
        written = written.saturating_add(n as u64);
        if written > artifact.decompressed_size {
            return Err(ModelStoreError::SizeMismatch {
                item: artifact.filename.clone(),
                expected: artifact.decompressed_size,
                actual: written,
            });
        }
        hasher.update(&buf[..n]);
        output.write_all(&buf[..n])?;
        on_bytes(written);
    }
    output.flush()?;

    if written != artifact.decompressed_size {
        return Err(ModelStoreError::SizeMismatch {
            item: artifact.filename.clone(),
            expected: artifact.decompressed_size,
            actual: written,
        });
    }
    let actual_sha = hex_encode(&hasher.finalize());
    if actual_sha != artifact.decompressed_sha256 {
        return Err(ModelStoreError::ChecksumMismatch {
            item: artifact.filename.clone(),
            expected: artifact.decompressed_sha256.clone(),
            actual: actual_sha,
        });
    }
    Ok(())
}

fn copy_and_verify_reused(
    source: &Path,
    dest: &Path,
    artifact: &CatalogArtifact,
) -> Result<(), ModelStoreError> {
    let mut input = File::open(source)?;
    let mut output = File::create(dest)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0_u8; BUFFER_SIZE];
    let mut written = 0_u64;
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        written = written.saturating_add(n as u64);
        if written > artifact.decompressed_size {
            let _ = fs::remove_file(dest);
            return Err(ModelStoreError::SizeMismatch {
                item: artifact.filename.clone(),
                expected: artifact.decompressed_size,
                actual: written,
            });
        }
        hasher.update(&buf[..n]);
        output.write_all(&buf[..n])?;
    }
    output.flush()?;
    let actual_sha = hex_encode(&hasher.finalize());
    if written != artifact.decompressed_size || actual_sha != artifact.decompressed_sha256 {
        let _ = fs::remove_file(dest);
        return Err(ModelStoreError::ChecksumMismatch {
            item: artifact.filename.clone(),
            expected: artifact.decompressed_sha256.clone(),
            actual: actual_sha,
        });
    }
    Ok(())
}

fn read_install_manifest(pack_dir: &Path) -> Result<InstallManifest, ModelStoreError> {
    let bytes = fs::read(pack_dir.join(INSTALL_MANIFEST_FILENAME))?;
    let manifest: InstallManifest = serde_json::from_slice(&bytes)
        .map_err(|err| ModelStoreError::InvalidPack(err.to_string()))?;
    if manifest.schema_version != 1 {
        return Err(ModelStoreError::InvalidPack(
            "unsupported install manifest schema".into(),
        ));
    }
    Ok(manifest)
}

fn verify_installed_sizes(pack_dir: &Path, manifest: &InstallManifest) -> bool {
    manifest.files.iter().all(|record| {
        is_safe_filename(&record.filename)
            && fs::metadata(pack_dir.join(&record.filename))
                .map(|meta| meta.is_file() && meta.len() == record.decompressed_size)
                .unwrap_or(false)
    })
}

fn verify_installed_pack_hashes(
    pack_dir: &Path,
    pack: &CatalogPack,
) -> Result<(), ModelStoreError> {
    let manifest = read_install_manifest(pack_dir)?;
    if manifest.id != pack.id || manifest.version != pack.version {
        return Err(ModelStoreError::InvalidPack(
            "installed manifest identity mismatch".into(),
        ));
    }
    for artifact in &pack.files {
        let path = pack_dir.join(&artifact.filename);
        let mut file = File::open(&path)?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0_u8; BUFFER_SIZE];
        let mut total = 0_u64;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total = total.saturating_add(n as u64);
            hasher.update(&buf[..n]);
        }
        if total != artifact.decompressed_size {
            return Err(ModelStoreError::SizeMismatch {
                item: artifact.filename.clone(),
                expected: artifact.decompressed_size,
                actual: total,
            });
        }
        let actual = hex_encode(&hasher.finalize());
        if actual != artifact.decompressed_sha256 {
            return Err(ModelStoreError::ChecksumMismatch {
                item: artifact.filename.clone(),
                expected: artifact.decompressed_sha256.clone(),
                actual,
            });
        }
    }
    Ok(())
}

fn write_file_atomic(path: &Path, bytes: &[u8]) -> Result<(), std::io::Error> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|err| err.error)?;
    Ok(())
}

fn move_dir(from: &Path, to: &Path) -> Result<(), std::io::Error> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use warp::Filter;

    struct FixtureArtifact {
        role: &'static str,
        filename: &'static str,
        raw: Vec<u8>,
        compressed: Vec<u8>,
        sha256: String,
        decompressed_sha256: String,
    }

    fn make_artifact(role: &'static str, filename: &'static str, raw: &[u8]) -> FixtureArtifact {
        let compressed = zstd::stream::encode_all(raw, 1).unwrap();
        let sha256 = sha256_hex(&compressed);
        let decompressed_sha256 = sha256_hex(raw);
        FixtureArtifact {
            role,
            filename,
            raw: raw.to_vec(),
            compressed,
            sha256,
            decompressed_sha256,
        }
    }

    fn make_catalog_fixture(
        version: &str,
        encoder_bytes: &[u8],
    ) -> (Vec<u8>, Vec<u8>, HashMap<String, Vec<u8>>, String) {
        let pack_json = serde_json::to_vec(&serde_json::json!({
            "name": "Nemotron Test",
            "language": "en",
            "sample_rate": 16000,
            "feature_dim": 80,
            "tokens": "tokens.txt",
            "encoder": "encoder.int8.onnx",
            "decoder": "decoder.int8.onnx",
            "joiner": "joiner.int8.onnx"
        }))
        .unwrap();
        let en_artifacts = vec![
            make_artifact("pack_manifest", "pack.json", &pack_json),
            make_artifact("tokens", "tokens.txt", b"<blk> 0\na 1\n"),
            make_artifact("encoder", "encoder.int8.onnx", encoder_bytes),
            make_artifact("decoder", "decoder.int8.onnx", b"shared-decoder"),
            make_artifact("joiner", "joiner.int8.onnx", b"shared-joiner"),
        ];
        let ru_pack_json = serde_json::to_vec(&serde_json::json!({
            "name": "T-One RU Test",
            "architecture": "tone_ctc",
            "language": "ru",
            "sample_rate": 8000,
            "feature_dim": 80,
            "tokens": "tokens.txt",
            "model": "model.onnx"
        }))
        .unwrap();
        let ru_artifacts = vec![
            make_artifact("pack_manifest", "pack.json", &ru_pack_json),
            make_artifact("tokens", "tokens.txt", b"<blk> 0\n\xd0\xb0 1\n"),
            make_artifact("model", "model.onnx", b"tone-ctc-ru"),
        ];

        let mut objects = HashMap::new();
        let serialize_files = |items: &[FixtureArtifact], objs: &mut HashMap<String, Vec<u8>>| {
            items
                .iter()
                .map(|a| {
                    objs.insert(format!("{}.zst", a.sha256), a.compressed.clone());
                    serde_json::json!({
                        "role": a.role,
                        "filename": a.filename,
                        "url": format!("{CATALOG_ORIGIN}/objects/sha256/{}.zst", a.sha256),
                        "size": a.compressed.len(),
                        "sha256": a.sha256,
                        "decompressed_size": a.raw.len(),
                        "decompressed_sha256": a.decompressed_sha256
                    })
                })
                .collect::<Vec<_>>()
        };

        let en_files = serialize_files(&en_artifacts, &mut objects);
        let ru_files = serialize_files(&ru_artifacts, &mut objects);

        let catalog_bytes = serde_json::to_vec(&serde_json::json!({
            "schema_version": 1,
            "kind": "transcription",
            "source": {
                "manifest_sha256": "0".repeat(64),
                "provenance_filename": "provenance.json",
                "provenance_sha256": "0".repeat(64),
                "staged_at": "2026-12-19T00:00:00Z",
                "licenses": []
            },
            "models": [
                {
                    "id": "nemotron-en-0.6b-160ms-int8",
                    "name": "Nemotron Speech Streaming 0.6B (160ms INT8)",
                    "language": "en",
                    "version": version,
                    "engine": "sherpa-onnx",
                    "architecture": "transducer",
                    "model_type": null,
                    "sample_rate": 16000,
                    "feature_dim": 80,
                    "streaming": {
                        "recommended_chunk_ms": 160,
                        "recommended_prime_silence_ms": 160
                    },
                    "selection": {
                        "tier": "balanced",
                        "default_for_language": true,
                        "min_ram_mb": 2048,
                        "recommended_threads": 4
                    },
                    "license": {
                        "id": "NVIDIA-Open-Model",
                        "upstream_url": "https://example.com/license"
                    },
                    "files": en_files
                },
                {
                    "id": "nemotron-en-0.6b-80ms-int8",
                    "name": "Nemotron Speech Streaming 0.6B (80ms INT8)",
                    "language": "en",
                    "version": version,
                    "engine": "sherpa-onnx",
                    "architecture": "transducer",
                    "model_type": null,
                    "sample_rate": 16000,
                    "feature_dim": 80,
                    "streaming": {
                        "recommended_chunk_ms": 80,
                        "recommended_prime_silence_ms": 80
                    },
                    "selection": {
                        "tier": "performance",
                        "default_for_language": false,
                        "min_ram_mb": 2048,
                        "recommended_threads": 4
                    },
                    "license": {
                        "id": "NVIDIA-Open-Model",
                        "upstream_url": "https://example.com/license"
                    },
                    "files": en_files
                },
                {
                    "id": "t-one-ru-ctc",
                    "name": "T-One Russian CTC",
                    "language": "ru",
                    "version": version,
                    "engine": "sherpa-onnx",
                    "architecture": "tone_ctc",
                    "model_type": null,
                    "sample_rate": 8000,
                    "feature_dim": 80,
                    "streaming": {
                        "recommended_chunk_ms": 160,
                        "recommended_prime_silence_ms": 160
                    },
                    "selection": {
                        "tier": "balanced",
                        "default_for_language": true,
                        "min_ram_mb": 1024,
                        "recommended_threads": 4
                    },
                    "license": {
                        "id": "Apache-2.0",
                        "upstream_url": "https://example.com/license"
                    },
                    "files": ru_files
                }
            ]
        }))
        .unwrap();

        let catalog_sha = sha256_hex(&catalog_bytes);
        let pointer_bytes = serde_json::to_vec(&serde_json::json!({
            "catalog_url": format!("{CATALOG_ORIGIN}/snapshots/{catalog_sha}/catalog.json"),
            "sha256": catalog_sha
        }))
        .unwrap();

        (pointer_bytes, catalog_bytes, objects, catalog_sha)
    }

    struct MockServerState {
        pointer: Vec<u8>,
        snapshots: HashMap<String, Vec<u8>>,
        objects: HashMap<String, Vec<u8>>,
        user_agents: Vec<String>,
        object_hits: usize,
        redirect_pointer: bool,
    }

    async fn spawn_mock_server(
        state: Arc<Mutex<MockServerState>>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let origin = format!("http://{addr}");

        let pointer_state = state.clone();
        let pointer_route = warp::path!("transcription" / "latest.json")
            .and(warp::header::optional::<String>("user-agent"))
            .map(move |ua: Option<String>| {
                let mut guard = pointer_state.lock().unwrap();
                if let Some(ua) = ua {
                    guard.user_agents.push(ua);
                }
                if guard.redirect_pointer {
                    return warp::http::Response::builder()
                        .status(302)
                        .header("location", "/elsewhere")
                        .body(Vec::new())
                        .unwrap();
                }
                warp::http::Response::builder()
                    .status(200)
                    .body(guard.pointer.clone())
                    .unwrap()
            });

        let snapshot_state = state.clone();
        let snapshot_route =
            warp::path!("snapshots" / String / "catalog.json").map(move |sha: String| {
                let guard = snapshot_state.lock().unwrap();
                match guard.snapshots.get(&sha) {
                    Some(bytes) => warp::http::Response::builder()
                        .status(200)
                        .body(bytes.clone())
                        .unwrap(),
                    None => warp::http::Response::builder()
                        .status(404)
                        .body(Vec::new())
                        .unwrap(),
                }
            });

        let object_state = state.clone();
        let object_route = warp::path!("objects" / "sha256" / String).map(move |name: String| {
            let mut guard = object_state.lock().unwrap();
            guard.object_hits += 1;
            match guard.objects.get(&name) {
                Some(bytes) => warp::http::Response::builder()
                    .status(200)
                    .body(bytes.clone())
                    .unwrap(),
                None => warp::http::Response::builder()
                    .status(404)
                    .body(Vec::new())
                    .unwrap(),
            }
        });

        let routes = pointer_route.or(snapshot_route).or(object_route);
        let handle = tokio::spawn(async move {
            warp::serve(routes).incoming(listener).run().await;
        });

        (origin, handle)
    }

    #[tokio::test]
    async fn downloads_verifies_reuses_and_prunes_catalog_packs() {
        let (pointer_v1, catalog_v1, objects_v1, sha_v1) =
            make_catalog_fixture("2026-01", b"encoder-v1");
        let state = Arc::new(Mutex::new(MockServerState {
            pointer: pointer_v1,
            snapshots: HashMap::from([(sha_v1, catalog_v1)]),
            objects: objects_v1,
            user_agents: Vec::new(),
            object_hits: 0,
            redirect_pointer: false,
        }));
        let (origin, server) = spawn_mock_server(state.clone()).await;

        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::with_test_origin(dir.path().to_path_buf(), origin);

        let events_v1 = Arc::new(Mutex::new(Vec::new()));
        let cb = events_v1.clone();
        let installed_v1 = store
            .ensure_latest_pack(ModelLanguage::En, move |progress| {
                cb.lock().unwrap().push(progress);
            })
            .await
            .unwrap();

        assert_eq!(installed_v1.id, "nemotron-en-0.6b-160ms-int8");
        assert_eq!(installed_v1.version, "2026-01");
        {
            let events = events_v1.lock().unwrap();
            assert_eq!(events.first(), Some(&ModelPackProgress::Checking));
            let download_events: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    ModelPackProgress::Downloading {
                        downloaded_bytes,
                        total_bytes,
                        completed_files,
                        total_files,
                        ..
                    } => Some((
                        *downloaded_bytes,
                        *total_bytes,
                        *completed_files,
                        *total_files,
                    )),
                    _ => None,
                })
                .collect();
            assert!(!download_events.is_empty());
            assert_eq!(download_events.first().unwrap().0, 0);
            let last_dl = download_events.last().unwrap();
            assert!(last_dl.1 > 0);
            assert_eq!(last_dl.0, last_dl.1);
            assert_eq!(last_dl.2, last_dl.3);
            assert!(download_events
                .windows(2)
                .all(|pair| pair[0].0 <= pair[1].0));

            let install_events: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    ModelPackProgress::Installing {
                        processed_bytes,
                        total_bytes,
                        completed_files,
                        total_files,
                        ..
                    } => Some((
                        *processed_bytes,
                        *total_bytes,
                        *completed_files,
                        *total_files,
                    )),
                    _ => None,
                })
                .collect();
            assert!(!install_events.is_empty());
            let last_install = install_events.last().unwrap();
            assert!(last_install.1 > 0);
            assert_eq!(last_install.0, last_install.1);
            assert_eq!(last_install.2, last_install.3);
        }
        assert_eq!(state.lock().unwrap().object_hits, 5);
        assert!(state
            .lock()
            .unwrap()
            .user_agents
            .iter()
            .any(|ua| ua.starts_with("scrybe/")));

        // Second check for same version emits Checking only and does not download again.
        let events_repeat = Arc::new(Mutex::new(Vec::new()));
        let cb2 = events_repeat.clone();
        let repeated = store
            .ensure_latest_pack(ModelLanguage::En, move |progress| {
                cb2.lock().unwrap().push(progress);
            })
            .await
            .unwrap();
        assert_eq!(repeated, installed_v1);
        assert_eq!(
            *events_repeat.lock().unwrap(),
            vec![ModelPackProgress::Checking]
        );
        assert_eq!(state.lock().unwrap().object_hits, 5);

        // Publish v2 with only encoder changed: decoder/joiner/tokens/pack.json are reused locally.
        let (pointer_v2, catalog_v2, objects_v2, sha_v2) =
            make_catalog_fixture("2026-02", b"encoder-v2-updated");
        {
            let mut guard = state.lock().unwrap();
            guard.pointer = pointer_v2;
            guard.snapshots.insert(sha_v2, catalog_v2);
            guard.objects.extend(objects_v2);
        }

        let installed_v2 = store
            .ensure_latest_pack(ModelLanguage::En, |_| {})
            .await
            .unwrap();
        assert_eq!(installed_v2.version, "2026-02");
        assert_ne!(installed_v2.dir_name, installed_v1.dir_name);
        // Only the 1 changed encoder file should have been downloaded from the server.
        assert_eq!(state.lock().unwrap().object_hits, 6);

        // Prune superseded v1 pack.
        store.prune_superseded_packs(ModelLanguage::En, &installed_v2.dir_name);
        assert!(!installed_v1.path.exists());
        assert!(installed_v2.path.exists());

        // Russian default pack downloads T-One CTC cleanly.
        let installed_ru = store
            .ensure_latest_pack(ModelLanguage::Ru, |_| {})
            .await
            .unwrap();
        assert_eq!(installed_ru.id, "t-one-ru-ctc");
        assert_eq!(installed_ru.language, ModelLanguage::Ru);
        assert_eq!(
            store.resolve_cached_pack(ModelLanguage::Ru),
            Some(installed_ru.clone())
        );
        let cached = store.list_cached_packs();
        assert_eq!(cached.len(), 2);
        assert_eq!(cached[0], installed_v2);
        assert_eq!(cached[1], installed_ru);

        server.abort();
    }

    #[tokio::test]
    async fn rejects_redirects_and_corrupted_artifacts() {
        let (pointer_v1, catalog_v1, mut objects_v1, sha_v1) =
            make_catalog_fixture("2026-01", b"encoder-v1");
        let catalog = TranscriptionCatalog::from_bytes(&catalog_v1, &sha_v1).unwrap();
        let pack = catalog.default_pack(ModelLanguage::En).unwrap();
        let encoder = pack
            .files
            .iter()
            .find(|file| file.role == "encoder")
            .unwrap();
        let object = objects_v1
            .get_mut(&format!("{}.zst", encoder.sha256))
            .unwrap();
        object[0] ^= 0xff;
        let state = Arc::new(Mutex::new(MockServerState {
            pointer: pointer_v1,
            snapshots: HashMap::from([(sha_v1, catalog_v1)]),
            objects: objects_v1,
            user_agents: Vec::new(),
            object_hits: 0,
            redirect_pointer: true,
        }));
        let (origin, server) = spawn_mock_server(state.clone()).await;

        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::with_test_origin(dir.path().to_path_buf(), origin);

        let err = store
            .ensure_latest_pack(ModelLanguage::En, |_| {})
            .await
            .unwrap_err();
        assert!(matches!(err, ModelStoreError::HttpStatus(302, _)));

        state.lock().unwrap().redirect_pointer = false;
        let err = store
            .ensure_latest_pack(ModelLanguage::En, |_| {})
            .await
            .unwrap_err();
        assert!(matches!(err, ModelStoreError::ChecksumMismatch { .. }));
        assert!(store.resolve_cached_pack(ModelLanguage::En).is_none());

        server.abort();
    }
}
