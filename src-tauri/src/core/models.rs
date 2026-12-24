// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The speech models Wordsplice can download, and their checksums.
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use futures_util::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::error::{AppError, Result};

pub const SOURCE: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub family: &'static str,
    pub file: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    pub english_only: bool,
    pub about: &'static str,
}

#[expect(clippy::too_many_arguments, reason = "a table row, only used just below")]
const fn m(
    id: &'static str, name: &'static str, family: &'static str, file: &'static str, bytes: u64,
    sha256: &'static str, english_only: bool, about: &'static str,
) -> Model {
    Model { id, name, family, file, bytes, sha256, english_only, about }
}

pub const MODELS: &[Model] = &[
    m("base.en", "Quick, English", "base.en", "ggml-base.en-q5_1.bin", 59_721_011,
      "4baf70dd0d7c4247ba2b81fafd9c01005ac77c2f9ef064e00dcf195d0e2fdd2f", true, "The fastest. Good when everyone speaks clearly."),
    m("base", "Quick, any language", "base", "ggml-base-q5_1.bin", 59_707_625,
      "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898", false, "Fast, in about 100 languages."),
    m("small.en", "Accurate, English", "small.en", "ggml-small.en-q5_1.bin", 190_098_681,
      "bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30", true, "Fewer mistakes with names. The best choice for most English shows."),
    m("small", "Accurate, any language", "small", "ggml-small-q5_1.bin", 190_085_487,
      "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb", false, "Fewer mistakes. The best choice for other languages."),
    m("large-v3-turbo", "Most accurate", "large-v3-turbo", "ggml-large-v3-turbo-q5_0.bin", 574_041_195,
      "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2", false, "Best with accents and jargon. Slower, and needs about 1 GB of memory."),
];

pub fn find(id: &str) -> Result<&'static Model> {
    MODELS.iter().find(|m| m.id == id).ok_or_else(|| AppError::not_found("speech model"))
}

pub fn path(dir: &Path, m: &Model) -> PathBuf {
    dir.join(m.file)
}

/// How much of an unfinished download is on disk.
pub fn partial(dir: &Path, m: &Model) -> u64 {
    std::fs::metadata(part(dir, m)).map_or(0, |f| f.len().min(m.bytes))
}

fn part(dir: &Path, m: &Model) -> PathBuf {
    dir.join(format!("{}.part", m.file))
}

/// Sizes are checked on every start; the checksum is verified at download time.
pub fn installed(dir: &Path, m: &Model) -> bool {
    std::fs::metadata(path(dir, m)).is_ok_and(|f| f.len() == m.bytes)
}

fn mismatch() -> AppError {
    AppError::new(
        "checksum",
        "The file does not match the published speech model, so it was not used.",
        "Download it again. If it keeps failing, your network may be altering downloads.",
    )
}

pub fn verify(path: &Path, m: &Model) -> Result<()> {
    let mut f = File::open(path)?;
    if f.metadata()?.len() != m.bytes {
        return Err(mismatch());
    }
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if hex == m.sha256 { Ok(()) } else { Err(mismatch()) }
}

/// Copies a model the user already has, after checking it.
pub fn import_file(src: &Path, dir: &Path) -> Result<&'static Model> {
    let len = std::fs::metadata(src)?.len();
    let m = MODELS.iter().find(|m| m.bytes == len).ok_or_else(mismatch)?;
    verify(src, m)?;
    let part = part(dir, m);
    std::fs::copy(src, &part)?;
    crate::platform::move_into_place(part.as_ref(), &path(dir, m))?;
    Ok(m)
}

/// Downloads with resume. The file only gets its real name once verified.
pub async fn download(
    base: &str, dir: &Path, m: &'static Model, cancel: &AtomicBool, mut progress: impl FnMut(u64),
) -> Result<()> {
    let part = part(dir, m);
    let mut have = std::fs::metadata(&part).map_or(0, |f| f.len());
    if have > m.bytes {
        std::fs::remove_file(&part)?;
        have = 0;
    }
    if have < m.bytes {
        let net = |e: reqwest::Error| {
            tracing::warn!(timeout = e.is_timeout(), "model download");
            AppError::new(
                "download",
                "The download stopped before it finished.",
                "Check your connection and press Download again. It continues from where it stopped.",
            )
        };
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(15))
            .read_timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(net)?;
        let mut req = http.get(format!("{base}/{}", m.file));
        if have > 0 {
            req = req.header("range", format!("bytes={have}-"));
        }
        let res = req.send().await.and_then(reqwest::Response::error_for_status).map_err(net)?;
        let resumed = res.status().as_u16() == 206;
        if !resumed {
            have = 0;
        }
        let mut f = std::fs::OpenOptions::new().create(true).write(true).append(resumed).truncate(!resumed).open(&part)?;
        let mut body = res.bytes_stream();
        while let Some(chunk) = body.next().await {
            if cancel.load(Ordering::SeqCst) {
                return Err(AppError::cancelled());
            }
            let chunk = chunk.map_err(net)?;
            f.write_all(&chunk)?;
            have += chunk.len() as u64;
            if have > m.bytes {
                drop(f);
                std::fs::remove_file(&part)?;
                return Err(mismatch());
            }
            progress(have);
        }
        f.sync_all()?;
    }
    let (p2, m2) = (part.clone(), *m);
    let ok = tokio::task::spawn_blocking(move || verify(&p2, &m2))
        .await
        .map_err(|_| AppError::cancelled())?;
    if let Err(e) = ok {
        std::fs::remove_file(&part)?;
        return Err(e);
    }
    crate::platform::move_into_place(&part, &path(dir, m))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny(data: &'static [u8], good: bool) -> &'static Model {
        let mut h: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
        if !good {
            h.replace_range(0..1, if h.starts_with('0') { "1" } else { "0" });
        }
        Box::leak(Box::new(Model {
            id: "t", name: "t", family: "t", file: "t.bin", bytes: data.len() as u64,
            sha256: Box::leak(h.into_boxed_str()), english_only: true, about: "",
        }))
    }

    fn serve(data: &'static [u8]) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            while let Ok((mut s, _)) = l.accept() {
                let mut b = [0u8; 4096];
                let n = s.read(&mut b).unwrap();
                let req = String::from_utf8_lossy(&b[..n]).to_lowercase();
                let from = req.split("range: bytes=").nth(1).and_then(|x| x.split('-').next()?.parse::<usize>().ok());
                let (status, body) = from.map_or((200, data), |f| (206, &data[f..]));
                write!(s, "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                s.write_all(body).unwrap();
            }
        });
        url
    }

    #[tokio::test]
    async fn downloads_resumes_and_rejects_tampering() {
        let data: &'static [u8] = Box::leak((0..200_000u32).map(|i| (i * 7) as u8).collect::<Vec<_>>().into_boxed_slice());
        let url = serve(data);
        let no = AtomicBool::new(false);
        let dir = tempfile::tempdir().unwrap();
        let good = tiny(data, true);
        std::fs::write(dir.path().join("t.bin.part"), &data[..50_000]).unwrap();
        let mut first = None;
        download(&url, dir.path(), good, &no, |n| { first.get_or_insert(n); }).await.unwrap();
        assert!(first.unwrap() > 50_000, "resumed");
        assert_eq!(std::fs::read(path(dir.path(), good)).unwrap(), data);

        let dir = tempfile::tempdir().unwrap();
        let bad = tiny(data, false);
        assert_eq!(download(&url, dir.path(), bad, &no, |_| {}).await.unwrap_err().code, "checksum");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "nothing left behind");
    }
}
