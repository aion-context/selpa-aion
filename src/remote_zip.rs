//! Reading one member out of a remote ZIP without downloading it.
//!
//! California publishes its legislative data as a single archive that is
//! rebuilt daily. The 2025–26 biennium file is **1.16 GB**, and the four
//! tables that carry the codes are 11.4 MB of it — 1.0%. Downloading a
//! gigabyte a day to read 242 sections of the Education Code would be absurd,
//! and it is unnecessary: the server sends `Accept-Ranges: bytes`.
//!
//! So this walks the archive backwards the way the format is designed to be
//! walked. The end-of-central-directory record sits in the last bytes; it
//! names the offset and size of the central directory; the central directory
//! names every member's offset, size and compression method. Three range
//! requests locate any member, and a fourth fetches it.
//!
//! Measured against the real archive: `LAW_SECTION_TBL.dat` costs 5.8 MB of a
//! 1,162 MB file, and a single section's text — `34 CFR`'s state-law
//! counterpart, Ed Code § 56341 — costs **2,293 bytes**.

use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::io::Read;

/// Spacing between live range requests.
const COURTESY_DELAY: std::time::Duration = std::time::Duration::from_millis(120);

/// Where the bytes come from. `Http` issues real range requests; `Bytes`
/// serves an in-memory archive so the parser can be tested without a network.
#[derive(Debug)]
pub enum Source {
    Http { url: String, agent: String },
    Bytes(Vec<u8>),
}

impl Source {
    pub fn http(url: impl Into<String>, agent: impl Into<String>) -> Self {
        Self::Http {
            url: url.into(),
            agent: agent.into(),
        }
    }

    /// Total length, and the validators that identify this exact archive.
    fn probe(&self) -> Result<Probe> {
        match self {
            Self::Bytes(bytes) => Ok(Probe {
                len: bytes.len() as u64,
                etag: None,
                last_modified: None,
            }),
            Self::Http { url, agent } => {
                let response = ureq::head(url)
                    .set("User-Agent", agent)
                    .timeout(std::time::Duration::from_secs(60))
                    .call()
                    .with_context(|| format!("HEAD {url}"))?;
                let header = |name: &str| response.header(name).map(ToString::to_string);
                let len: u64 = header("content-length")
                    .context("upstream did not report a content length")?
                    .parse()
                    .context("content length was not a number")?;
                // Without range support the whole design collapses into a 1 GB
                // download, so refuse rather than silently doing that.
                let ranges = header("accept-ranges").unwrap_or_default();
                anyhow::ensure!(
                    ranges.eq_ignore_ascii_case("bytes"),
                    "upstream does not accept range requests (accept-ranges: {ranges:?}); \
                     reading one member would mean downloading {len} bytes"
                );
                Ok(Probe {
                    len,
                    etag: header("etag"),
                    last_modified: header("last-modified"),
                })
            }
        }
    }

    /// Inclusive byte range, as HTTP defines it.
    fn range(&self, from: u64, to: u64) -> Result<Vec<u8>> {
        anyhow::ensure!(from <= to, "empty range {from}-{to}");
        match self {
            Self::Bytes(bytes) => {
                let end = usize::try_from(to + 1)?.min(bytes.len());
                let start = usize::try_from(from)?;
                anyhow::ensure!(start <= end, "range {from}-{to} is outside the archive");
                Ok(bytes[start..end].to_vec())
            }
            Self::Http { url, agent } => {
                // Reading a whole part means one request per section. leginfo
                // is a public service with no published quota, so requests are
                // spaced rather than fired as fast as the socket allows.
                std::thread::sleep(COURTESY_DELAY);
                let mut last = None;
                for attempt in 0..4u32 {
                    if attempt > 0 {
                        std::thread::sleep(std::time::Duration::from_secs(2u64.pow(attempt)));
                    }
                    match ureq::get(url)
                        .set("User-Agent", agent)
                        .set("Range", &format!("bytes={from}-{to}"))
                        .timeout(std::time::Duration::from_secs(300))
                        .call()
                    {
                        Ok(response) => {
                            // 200 means the server ignored the range and is
                            // sending the whole file; treat that as a failure
                            // rather than buffering a gigabyte.
                            anyhow::ensure!(
                                response.status() == 206,
                                "upstream ignored the range request (status {})",
                                response.status()
                            );
                            let mut body = Vec::new();
                            response.into_reader().read_to_end(&mut body)?;
                            return Ok(body);
                        }
                        Err(ureq::Error::Status(code, _)) if code == 429 || code >= 500 => {
                            last = Some(anyhow::anyhow!("GET {url} range {from}-{to}: {code}"));
                        }
                        Err(e) => bail!("GET {url} range {from}-{to}: {e}"),
                    }
                }
                Err(last.unwrap_or_else(|| anyhow::anyhow!("range request exhausted retries")))
            }
        }
    }
}

struct Probe {
    len: u64,
    etag: Option<String>,
    last_modified: Option<String>,
}

/// One member of the archive, as the central directory describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// 0 = stored, 8 = deflate. Nothing else is produced by this publisher.
    pub method: u16,
    pub compressed: u64,
    pub uncompressed: u64,
    /// Offset of the member's local file header.
    pub header_offset: u64,
}

/// The archive's identity, carried into the signed payload so a run is
/// replayable and a rebuild is detectable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub len: u64,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

#[derive(Debug)]
pub struct RemoteZip {
    source: Source,
    pub identity: Identity,
    entries: BTreeMap<String, Entry>,
}

/// How much of the tail to read looking for the end-of-central-directory
/// record. The record is 22 bytes plus a comment of up to 64 KB.
const TAIL: u64 = 66_000;

impl RemoteZip {
    pub fn open(source: Source) -> Result<Self> {
        let probe = source.probe()?;
        anyhow::ensure!(probe.len >= 22, "archive is too small to be a zip");
        let tail_len = TAIL.min(probe.len);
        let tail = source.range(probe.len - tail_len, probe.len - 1)?;

        let eocd = find_eocd(&tail).context(
            "no end-of-central-directory record in the archive tail; \
             upstream sent something that is not a zip",
        )?;
        let mut entry_count = u64::from(u16::from_le_bytes([tail[eocd + 10], tail[eocd + 11]]));
        let mut cd_size = u64::from(u32::from_le_bytes(tail[eocd + 12..eocd + 16].try_into()?));
        let mut cd_offset = u64::from(u32::from_le_bytes(tail[eocd + 16..eocd + 20].try_into()?));

        // The classic record counts entries in 16 bits. The real archive holds
        // 201,657 members, so the count saturates and the true figures live in
        // a ZIP64 record that the locator points back to. Reading the
        // saturated values instead would truncate the directory at 65,535.
        if entry_count == u64::from(u16::MAX)
            || cd_size == u64::from(u32::MAX)
            || cd_offset == u64::from(u32::MAX)
        {
            let (count, size, offset) = zip64_locate(&source, &tail, probe.len)?;
            entry_count = count;
            cd_size = size;
            cd_offset = offset;
        }

        anyhow::ensure!(
            cd_offset + cd_size <= probe.len,
            "central directory runs past the end of the archive"
        );

        let cd = source.range(cd_offset, cd_offset + cd_size - 1)?;
        let entries = parse_central_directory(&cd)?;
        anyhow::ensure!(
            entries.len() as u64 == entry_count,
            "central directory holds {} entries, the record claims {entry_count}",
            entries.len()
        );

        Ok(Self {
            source,
            identity: Identity {
                len: probe.len,
                etag: probe.etag,
                last_modified: probe.last_modified,
            },
            entries,
        })
    }

    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.get(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Fetches and decompresses one member.
    ///
    /// The local header's extra field is not always the same length as the
    /// central directory's, so its own length must be read rather than
    /// assumed — getting this wrong yields a stream that inflates to garbage
    /// instead of failing.
    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        let entry = self
            .entries
            .get(name)
            .with_context(|| format!("`{name}` is not in the archive"))?;

        let header = self
            .source
            .range(entry.header_offset, entry.header_offset + 29)?;
        anyhow::ensure!(
            header.len() >= 30 && header[..4] == [0x50, 0x4b, 0x03, 0x04],
            "no local file header at the offset the central directory gave for `{name}`"
        );
        let name_len = u64::from(u16::from_le_bytes([header[26], header[27]]));
        let extra_len = u64::from(u16::from_le_bytes([header[28], header[29]]));
        let start = entry.header_offset + 30 + name_len + extra_len;

        if entry.compressed == 0 {
            return Ok(Vec::new());
        }
        let raw = self.source.range(start, start + entry.compressed - 1)?;
        let data = match entry.method {
            0 => raw,
            8 => {
                let mut out = Vec::with_capacity(usize::try_from(entry.uncompressed)?);
                flate2::read::DeflateDecoder::new(&raw[..])
                    .read_to_end(&mut out)
                    .with_context(|| format!("inflating `{name}`"))?;
                out
            }
            other => bail!("`{name}` uses compression method {other}, which is not supported"),
        };
        anyhow::ensure!(
            data.len() as u64 == entry.uncompressed,
            "`{name}` inflated to {} bytes, the directory says {}",
            data.len(),
            entry.uncompressed
        );
        Ok(data)
    }

    /// What one member costs to fetch, for reporting a plan before running it.
    pub fn cost(&self, names: &[&str]) -> u64 {
        names
            .iter()
            .filter_map(|n| self.entries.get(*n))
            .map(|e| e.compressed)
            .sum()
    }
}

/// Follows the ZIP64 locator to the ZIP64 end-of-central-directory record and
/// reads the counts the classic record could not hold.
fn zip64_locate(source: &Source, tail: &[u8], archive_len: u64) -> Result<(u64, u64, u64)> {
    const LOCATOR: [u8; 4] = [0x50, 0x4b, 0x06, 0x07];
    let at = (0..tail.len().saturating_sub(19))
        .rev()
        .find(|&i| tail[i..i + 4] == LOCATOR)
        .context("archive saturates the classic record but carries no ZIP64 locator")?;
    let record_offset = u64::from_le_bytes(tail[at + 8..at + 16].try_into()?);
    anyhow::ensure!(
        record_offset + 56 <= archive_len,
        "the ZIP64 locator points past the end of the archive"
    );
    let record = source.range(record_offset, record_offset + 55)?;
    anyhow::ensure!(
        record[..4] == [0x50, 0x4b, 0x06, 0x06],
        "no ZIP64 end-of-central-directory record where the locator points"
    );
    Ok((
        u64::from_le_bytes(record[32..40].try_into()?),
        u64::from_le_bytes(record[40..48].try_into()?),
        u64::from_le_bytes(record[48..56].try_into()?),
    ))
}

fn find_eocd(tail: &[u8]) -> Option<usize> {
    const SIG: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
    (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| tail[i..i + 4] == SIG)
}

fn parse_central_directory(cd: &[u8]) -> Result<BTreeMap<String, Entry>> {
    let mut entries = BTreeMap::new();
    let mut at = 0usize;
    while at + 46 <= cd.len() && cd[at..at + 4] == [0x50, 0x4b, 0x01, 0x02] {
        let method = u16::from_le_bytes([cd[at + 10], cd[at + 11]]);
        let compressed = u64::from(u32::from_le_bytes(cd[at + 20..at + 24].try_into()?));
        let uncompressed = u64::from(u32::from_le_bytes(cd[at + 24..at + 28].try_into()?));
        let name_len = u16::from_le_bytes([cd[at + 28], cd[at + 29]]) as usize;
        let extra_len = u16::from_le_bytes([cd[at + 30], cd[at + 31]]) as usize;
        let comment_len = u16::from_le_bytes([cd[at + 32], cd[at + 33]]) as usize;
        let header_offset = u64::from(u32::from_le_bytes(cd[at + 42..at + 46].try_into()?));
        anyhow::ensure!(
            header_offset != u64::from(u32::MAX),
            "a member's offset is held in a ZIP64 extra field, which this \
             reader does not unpack; the archive has grown past 4 GB"
        );
        let name_end = at + 46 + name_len;
        anyhow::ensure!(name_end <= cd.len(), "central directory entry is truncated");
        let name = String::from_utf8_lossy(&cd[at + 46..name_end]).into_owned();
        entries.insert(
            name.clone(),
            Entry {
                name,
                method,
                compressed,
                uncompressed,
                header_offset,
            },
        );
        at = name_end + extra_len + comment_len;
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a real, minimal zip so the parser is tested against the format
    /// rather than against a mock of it. Fixture members are a few bytes, so
    /// the width casts a real writer would have to guard cannot overflow here.
    #[allow(clippy::cast_possible_truncation)]
    fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (name, body) in members {
            let offset = out.len() as u32;
            let size = body.len() as u32;
            out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
            out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // version..time
            out.extend_from_slice(&0u32.to_le_bytes()); // crc, unchecked here
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            // A local extra field the central directory does not have, which
            // is the case this reader has to get right.
            out.extend_from_slice(&4u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&[0xaa; 4]);
            out.extend_from_slice(body);

            directory.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
            directory.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            directory.extend_from_slice(&0u32.to_le_bytes());
            directory.extend_from_slice(&size.to_le_bytes());
            directory.extend_from_slice(&size.to_le_bytes());
            directory.extend_from_slice(&(name.len() as u16).to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes()); // no extra here
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u32.to_le_bytes());
            directory.extend_from_slice(&offset.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
        }
        let cd_offset = out.len() as u32;
        let cd_size = directory.len() as u32;
        out.extend_from_slice(&directory);
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(members.len() as u16).to_le_bytes());
        out.extend_from_slice(&(members.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn fixture() -> RemoteZip {
        let zip = build_zip(&[
            ("LAW_SECTION_TBL.dat", b"`EDC56341.2007`\t`EDC`\n" as &[u8]),
            ("LAW_TOC_TBL.dat", b"toc rows"),
            (
                "LAW_SECTION_TBL_45077.lob",
                b"<caml:Content><p>(a) text</p></caml:Content>",
            ),
        ]);
        RemoteZip::open(Source::Bytes(zip)).expect("fixture opens")
    }

    #[test]
    fn the_central_directory_is_read_without_the_archive_body() {
        let zip = fixture();
        assert_eq!(zip.len(), 3);
        let names: Vec<&str> = zip.names().collect();
        assert!(names.contains(&"LAW_SECTION_TBL.dat"));
        assert!(names.contains(&"LAW_SECTION_TBL_45077.lob"));
    }

    #[test]
    fn a_member_is_extracted_by_offset() {
        let zip = fixture();
        assert_eq!(zip.read("LAW_TOC_TBL.dat").unwrap(), b"toc rows");
        assert_eq!(
            zip.read("LAW_SECTION_TBL_45077.lob").unwrap(),
            b"<caml:Content><p>(a) text</p></caml:Content>"
        );
    }

    #[test]
    fn the_local_extra_field_length_is_read_not_assumed() {
        // The fixture gives local headers a 4-byte extra field the central
        // directory does not have. Assuming the two match yields a member
        // shifted by four bytes — data that inflates to garbage rather than
        // failing loudly, which is the worst kind of wrong.
        let zip = fixture();
        assert_eq!(
            zip.read("LAW_SECTION_TBL.dat").unwrap(),
            b"`EDC56341.2007`\t`EDC`\n"
        );
    }

    #[test]
    fn an_unknown_member_is_an_error_not_an_empty_read() {
        let error = fixture().read("NOPE.dat").unwrap_err().to_string();
        assert!(error.contains("is not in the archive"));
    }

    #[test]
    fn cost_is_reported_before_anything_is_fetched() {
        let zip = fixture();
        let cost = zip.cost(&["LAW_TOC_TBL.dat", "NOPE.dat"]);
        assert_eq!(cost, 8, "only the members that exist are counted");
    }

    #[test]
    fn something_that_is_not_a_zip_is_refused() {
        let error = RemoteZip::open(Source::Bytes(vec![b'x'; 4096]))
            .unwrap_err()
            .to_string();
        assert!(error.contains("end-of-central-directory"), "got: {error}");
    }

    #[test]
    fn a_truncated_archive_is_refused() {
        assert!(RemoteZip::open(Source::Bytes(vec![0u8; 8])).is_err());
    }

    #[test]
    fn a_directory_entry_count_mismatch_is_caught() {
        let mut zip = build_zip(&[("a.dat", b"one")]);
        // Claim two entries where the directory holds one.
        let n = zip.len();
        zip[n - 12] = 2;
        let error = RemoteZip::open(Source::Bytes(zip)).unwrap_err().to_string();
        assert!(error.contains("the record claims"), "got: {error}");
    }

    #[test]
    fn identity_is_carried_so_a_run_can_be_replayed() {
        let zip = fixture();
        assert!(zip.identity.len > 0);
        assert_eq!(zip.identity.etag, None, "an in-memory archive has no ETag");
    }
}
