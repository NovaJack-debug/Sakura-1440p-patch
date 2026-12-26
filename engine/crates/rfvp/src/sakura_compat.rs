//! Read-only compatibility with rfvp-rewind/1..3. Derived from Favorite HD
//! rewind_compat. Sakura recognizes both insertion layouts by comparing
//! the metadata position and file size with the supported plain revisions.
use super::{jump_delta, ScriptRevision};
use crate::script::parser::sakura::{self as layout, target};
use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use std::io::Read;
use std::ops::Range;

type Edits = Vec<(usize, Vec<u8>)>;

#[derive(Deserialize)]
struct Implementation {
    id: String,
    version: String,
}

fn identifier(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c))
}

// Canonical v2 proof: sorted little-endian u32 PC, u8 width, then the
// displaced instruction bytes. Never hash a serializer's JSON formatting.
fn native_digest(edits: &Edits) -> Result<String> {
    let mut native = Vec::new();
    for (pc, bytes) in edits {
        native.extend_from_slice(&u32::try_from(*pc)?.to_le_bytes());
        native.push(u8::try_from(bytes.len())?);
        native.extend_from_slice(bytes);
    }
    digest(&native)
}

#[derive(Deserialize)]
struct Descriptor {
    #[serde(default)]
    schema: String,
    hash: String,
    original: String,
    size: usize,
    start: Option<usize>,
    length: Option<usize>,
    edits: Vec<(usize, String)>,
    implementation: Option<Implementation>,
    targets: Option<Vec<(usize, usize)>>,
    native_sha256: Option<String>,
    block_sha256: Option<String>,
    kind: Option<String>,
    game: Option<String>,
    script_version: Option<String>,
    script_regions: Option<ScriptRegions>,
}

fn digest(b: &[u8]) -> Result<String> {
    use std::fmt::Write;
    let mut result = String::with_capacity(64);
    for n in crate::vm_runner::sakura_rewind::digest(b)? {
        write!(result, "{n:02x}")?;
    }
    Ok(result)
}

fn branch(op: u8, at: usize) -> Vec<u8> {
    let mut v = vec![op];
    v.extend_from_slice(&(at as u32).to_le_bytes());
    v
}

fn has(b: &[u8], needle: &[u8]) -> bool {
    b.windows(needle.len()).any(|v| v == needle)
}

// Retail and Steam keep separate, pinned script identities.
// A manifest may describe edits, never add a new trusted game revision.
const MAX_EXTRA: usize = 65536;
const MAX_META: u64 = 16384;
#[derive(Deserialize)]
struct Profile {
    game: String,
    file: String,
    original: String,
    dialogue_prefix: usize,
    dialogue_size: usize,
    metadata_size: usize,
}

impl Profile {
    fn revision(&self) -> Result<ScriptRevision> {
        Ok(match self.game.as_str() {
            "sakura" => ScriptRevision::Original,
            "sakura-v020" => ScriptRevision::Chinese020,
            "sakura-steam" => ScriptRevision::Steam,
            "sakura-steam-118" => ScriptRevision::Steam118,
            _ => bail!("unknown embedded script profile"),
        })
    }
}

// Also consumable by the standalone descriptor writer. Only the copy
// embedded at build time is trusted, never a catalog alongside the game.
fn profiles() -> Result<[Profile; 4]> {
    Ok(serde_json::from_str(include_str!("rewind-games.json"))?)
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Report {
    pub strategy: &'static str,
    pub ignored_metadata: bool,
    pub hooks: usize,
}
struct Plan {
    edits: Edits,
    start: usize,
    end: usize,
}

fn jump_sites(b: &[u8], section: Range<usize>) -> Result<Vec<(usize, usize)>> {
    let limit = target_of_header(b).min(section.start);
    let code = b.get(..limit).context("invalid code length")?;
    let mut pc = 4;
    let mut hooks = vec![];
    while pc < code.len() {
        let next = layout::next(code, pc).context("invalid instruction before rewind block")?;
        if matches!(code[pc], 2 | 6 | 7) && section.contains(&target(code, pc)) {
            ensure!(
                code[pc] == 6 && hooks.len() < 13,
                "unexpected reference to rewind block"
            );
            hooks.push((pc, target(code, pc)));
        }
        pc = next;
    }
    Ok(hooks)
}
fn target_of_header(b: &[u8]) -> usize {
    u32::from_le_bytes(b[..4].try_into().unwrap()) as usize
}

impl Plan {
    // Strip the extension in memory before the VM sees any script. All
    // branches are verified on opcode boundaries and the resulting bytes
    // must match a supported unmodified HCB, not just a sidecar claim.
    fn restore(mut self, b: &[u8], rev: ScriptRevision, hash: &str) -> Result<Vec<u8>> {
        self.edits.sort_by_key(|v| v.0);
        let segment = b
            .get(self.start..self.end)
            .context("invalid rewind block")?;
        ensure!(
            has(segment, &[3, 96, 0]) && has(segment, &[3, 40, 0]) && has(segment, &[3, 133, 0]),
            "missing rewind operations"
        );
        let hooks = jump_sites(b, self.start..self.end)?;
        ensure!(
            matches!(hooks.len(), 9 | 11 | 12 | 13)
                && hooks.iter().map(|x| x.0).eq(self.edits.iter().map(|x| x.0)),
            "unmapped rewind hook"
        );
        let mut raw = [&b[..self.start], &b[self.end..]].concat();
        raw[..4].copy_from_slice(&(rev.code_end() as u32).to_le_bytes());
        let mut prev = 4;
        for (pc, v) in &self.edits {
            ensure!(
                *pc >= prev && matches!(v.len(), 5 | 6 | 8) && *pc + v.len() <= rev.code_end(),
                "invalid rewind hook"
            );
            // Hook sources were decoded by jump_sites. The original span
            // must also terminate exactly on an instruction boundary.
            let mut i = 0;
            while i < v.len() {
                i = layout::next(v, i).context("partial original instruction")?;
            }
            // Sakura 1.05/1.06 leaves the last HistorySet in an 8-byte
            // displaced row intact. Other builds pad with NOP or RET.
            let padding = &b[pc + 5..pc + v.len()];
            ensure!(
                padding == &v[5..] || padding.iter().all(|x| matches!(x, 0 | 4)),
                "invalid hook padding"
            );
            raw[*pc..*pc + v.len()].copy_from_slice(v);
            prev = *pc + v.len();
        }
        ensure!(digest(&raw)? == hash, "ordinary HCB hash mismatch");
        let sites = layout::resolve(&raw)?
            .rewind
            .context("missing rewind layout")?;
        let log = sites.log.context("missing LOG layout")?;
        let hit = |pc: usize| self.edits.iter().any(|(v, _)| *v == pc);
        ensure!(
            sites.rows.into_iter().all(hit) && hit(sites.commit) && hit(log.click),
            "incomplete history bindings"
        );
        Ok(raw)
    }
}

const SCHEMA: &str = "rfvp-rewind/3";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScriptRegions {
    file: String,
    algorithm: String,
    regions: Regions,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Regions {
    dialogue: Span,
    history: Span,
    metadata: Span,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Span {
    start: String,
    end: String,
    sha256: String,
}
impl Span {
    fn check(&self, raw: &[u8], lo: usize, hi: usize) -> Result<()> {
        ensure!(
            self.start == format!("0x{lo:X}")
                && self.end == format!("0x{hi:X}")
                && self.sha256 == digest(raw.get(lo..hi).context("invalid region")?)?,
            "script region mismatch"
        );
        Ok(())
    }
}
impl Descriptor {
    fn check_regions(&self, raw: &[u8], profile: &Profile) -> Result<()> {
        let hash = &profile.original;
        let meta = self.script_regions.as_ref().context("missing regions")?;
        let version = format!("sha256-{}", &hash[..16]);
        ensure!(
            &self.original == hash
                && self.game.as_ref() == Some(&profile.game)
                && self.script_version.as_ref() == Some(&version)
                && meta.file == profile.file
                && meta.algorithm == "sha256",
            "wrong script version"
        );
        let g = layout::resolve(raw)?.rewind.context("missing dialogue")?;
        let log = g.log.context("missing LOG")?;
        let start = g.rows[0]
            .checked_sub(profile.dialogue_prefix)
            .context("invalid dialogue region")?;
        let first = log.hits[0]
            .checked_sub(0x353)
            .context("invalid history region")?;
        let end = start + profile.dialogue_size;
        ensure!(
            end == g.cleanup + 15
                && end <= first
                && target_of_header(raw) + profile.metadata_size == raw.len(),
            "script region boundaries changed"
        );
        meta.regions.dialogue.check(raw, start, end)?;
        meta.regions.history.check(raw, first, log.click + 0x80)?;
        meta.regions
            .metadata
            .check(raw, target_of_header(raw), raw.len())
    }

    fn check_plain(&self, raw: &[u8], profile: &Profile) -> Result<()> {
        let source = self
            .implementation
            .as_ref()
            .context("missing implementation")?;
        ensure!(
            self.schema == SCHEMA
                && self.kind.as_deref() == Some("plain")
                && self.hash == profile.original
                && self.size == raw.len()
                && identifier(&source.id)
                && identifier(&source.version)
                && self.start == Some(0)
                && self.length == Some(0)
                && self.edits.is_empty()
                && self.targets.as_deref() == Some(&[][..])
                && self.native_sha256.is_none()
                && self.block_sha256.is_none(),
            "invalid plain HCB declaration"
        );
        self.check_regions(raw, profile)
    }

    fn decode(&self, b: &[u8], hash: &str, section: Range<usize>, ordinary: &str) -> Result<Plan> {
        ensure!(
            self.hash.eq_ignore_ascii_case(hash)
                && self.original.eq_ignore_ascii_case(ordinary)
                && matches!(
                    self.schema.as_str(),
                    "rfvp-rewind/1" | "rfvp-rewind/2" | SCHEMA
                )
                && (self.schema != SCHEMA
                    || (self.kind.as_deref() == Some("hcb") && self.hash == hash))
                && self.size == b.len() - section.len()
                && self.start == Some(section.start)
                && self.length == Some(section.len())
                && matches!(self.edits.len(), 9 | 11 | 12 | 13),
            "invalid rewind declaration"
        );
        let mut edits = Vec::new();
        for (pc, s) in &self.edits {
            ensure!(
                s.bytes().all(|c| c.is_ascii_hexdigit())
                    && matches!(s.len(), 10 | 12 | 16)
                    && (self.schema != SCHEMA || !s.bytes().any(|x| x.is_ascii_uppercase())),
                "bad instruction size"
            );
            edits.push((
                *pc,
                (0..s.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&s[i..i + 2], 16))
                    .collect::<Result<Vec<_>, _>>()?,
            ));
        }
        if self.schema != "rfvp-rewind/1" {
            let source = self
                .implementation
                .as_ref()
                .context("missing rewind implementation")?;
            ensure!(
                identifier(&source.id) && identifier(&source.version),
                "invalid rewind implementation"
            );
            let targets = self.targets.as_ref().context("missing rewind targets")?;
            ensure!(
                targets.len() == edits.len()
                    && targets.iter().map(|t| t.0).eq(edits.iter().map(|e| e.0))
                    && *targets == jump_sites(b, section.clone())?,
                "hook target mismatch"
            );
            ensure!(
                self.native_sha256.as_deref() == Some(native_digest(&edits)?.as_str())
                    && self.block_sha256.as_deref() == Some(digest(&b[section.clone()])?.as_str()),
                "rewind proof mismatch"
            );
        }

        Ok(Plan {
            edits,
            start: section.start,
            end: section.end,
        })
    }
}
// Recover the displaced operations from the fork's own trampolines. These
// patterns describe instructions (including their returns), not game addresses.
fn dynamic(b: &[u8], block: Range<usize>) -> Result<Plan> {
    let h = jump_sites(b, block.clone())?;
    let (start, end) = (block.start, block.end);
    let inline = h.len() == 11;
    let deferred = h.len() == 9;
    ensure!(matches!(h.len(), 9 | 11 | 12 | 13), "unsupported hook set");
    let pos = if deferred { 0 } else { 2 };
    let (origin, first) = h[pos];
    let segment = &b[start..end];
    ensure!(
        first + 32 <= end && target(b, first + 17) == origin + 5 && h[pos + 3].1 == first + 22,
        "unverified legacy save/load code"
    );
    let mut edits = Vec::new();
    // Every hook has a unique entry point. When possible recover the
    // instructions immediately before its jump back into the original code.
    let body = |idx: usize| -> Result<&[u8]> {
        let p = h[idx].1;
        let next = h
            .iter()
            .map(|x| x.1)
            .filter(|&n| n > p)
            .min()
            .unwrap_or(end);
        ensure!(
            next >= p + 8 && h.iter().filter(|x| x.1 == p).count() == 1,
            "ambiguous hook"
        );
        Ok(&b[p..next])
    };
    let echoed = |i: usize, width: usize| -> Result<Vec<u8>> {
        let code = body(i)?;
        let resume = branch(6, h[i].0 + width);
        let mut chunks = code.windows(width + 5).filter(|p| p[width..] == resume);
        let v = chunks.next().context("missing hook return")?;
        ensure!(chunks.next().is_none(), "duplicate hook return");
        Ok(v[..width].to_vec())
    };
    if !deferred {
        edits.push((h[0].0, echoed(0, 5)?));
        let post = branch(7, h[1].0 + 10);
        let code = body(1)?;
        ensure!(
            code[0] == 7 && has(code, &branch(6, h[1].0 + 5)),
            "bad snapshot condition"
        );
        edits.push((h[1].0, post));
    }
    edits.push((origin, echoed(pos, 5)?));
    for i in [pos + 1, pos + 2] {
        let code = body(i)?;
        ensure!(
            code.len() >= 10 && code[0] == 2 && code[5] == 6 && target(code, 5) == h[i].0 + 8,
            "invalid history row return"
        );
        let call = target(code, 0);
        ensure!(block.contains(&call) && b[call] == 1, "bad history helper");
        let mark = b[call..end]
            .windows(9)
            .take(96)
            .find(|x| x[..3] == [12, 2, 15] && x[5..] == [3, 26, 0, 4])
            .context("missing HistorySet")?;
        let pc = h[i].0;
        let width = if b.get(pc + 5..pc + 8) == Some(&[3, 26, 0]) {
            5
        } else {
            8
        };
        edits.push((pc, mark[..width].to_vec()));
    }
    edits.push((h[pos + 3].0, body(pos + 3)?[..5].to_vec()));
    if deferred {
        edits.push((h[4].0, echoed(4, 5)?));
        edits.push((h[5].0, body(5)?[..5].to_vec()));
        edits.push((h[6].0, echoed(6, 5)?));
    } else {
        let site = h[6].0;
        let back = branch(6, site + if inline { 8 } else { 13 });
        let code = body(6)?;
        ensure!(
            has(code, &back) || has(code, &branch(7, target(&back, 0))),
            "missing early return"
        );
        edits.push((site, back));
        if inline {
            let pc = h[7].0;
            let mut op = vec![8, 22, 18];
            op.extend(branch(6, pc + 13));
            ensure!(has(body(7)?, &op), "missing FHD return");
            edits.push((pc, op));
            edits.push((h[8].0, echoed(8, 5)?));
        } else {
            for i in 7..=9 {
                edits.push((h[i].0, echoed(i, 6)?));
            }
        }
    }
    let close = h.len() - if h.len() == 13 { 3 } else { 2 };
    let unload = body(close)?;
    // Sakura clears its rollback slot before Load. Other forks do that
    // after ThreadNext. Match the whole sequence and its following JMP.
    let clear = [8, 21, unload[1], unload[2]];
    let patterns = [
        [&clear[..], &[3, 40, 0, 3, 133, 0]].concat(),
        [&[3, 133, 0][..], &clear].concat(),
    ];
    let exit = patterns
        .iter()
        .find_map(|prefix| {
            let n = prefix.len();
            unload
                .windows(n + 5)
                .find(|p| p.starts_with(prefix) && p[n] == 6)
                .map(|p| p[n..].to_vec())
        })
        .context("missing LOG exit")?;
    edits.push((h[close].0, exit));
    if h.len() == 13 {
        edits.push((h[11].0, echoed(11, 5)?));
    }
    let i = h.len() - 1;
    // Some upstream builds share the voice branch with the exit routine.
    let resume = branch(6, h[i].0 + 5);
    let raw = segment
        .windows(10)
        .find(|p| p[0] == 15 && p[3..5] == [12, 1] && p[5..] == resume)
        .context("missing voice return")?;
    edits.push((h[i].0, raw[..5].to_vec()));
    Ok(Plan { edits, start, end })
}

fn fallback(b: &[u8], section: Range<usize>) -> Result<Plan> {
    // Legacy equivalent of the shipped 1.05 normalizer. The final ordinary
    // digest and the full set of source branches are still mandatory.
    ensure!(
        b.len() == jump_delta::NATIVE_LENGTH
            && super::crc32(b) == jump_delta::NATIVE_CRC32
            && section.end == jump_delta::NATIVE_CODE_END,
        "unrecognized legacy script"
    );
    let mut edits: Edits = vec![];
    for &(pc, bytes) in jump_delta::ORIGINAL_EDITS {
        if bytes.len() == 3 {
            let (site, v) = edits.last_mut().context("absent padded edit")?;
            ensure!(*site + v.len() == pc, "invalid padding");
            v.extend_from_slice(bytes);
        } else {
            edits.push((pc, bytes.to_vec()));
        }
    }
    Ok(Plan {
        edits,
        start: section.start,
        end: section.end,
    })
}

fn inspect(bytes: Vec<u8>, metadata: Option<&[u8]>) -> Result<(Vec<u8>, ScriptRevision, Report)> {
    ensure!(
        bytes.len() >= 16 && bytes.len() <= super::ORIGINAL_LENGTH + MAX_EXTRA,
        "E207 脚本长度异常"
    );
    let table = target_of_header(&bytes);
    ensure!((4..=bytes.len() - 12).contains(&table), "E207 脚本头部无效");
    let descriptor = metadata
        .filter(|v| v.len() <= MAX_META as usize)
        .and_then(|v| serde_json::from_slice::<Descriptor>(v).ok());
    let hash = digest(&bytes)?;
    let catalog = profiles()?;
    for profile in &catalog {
        let rev = profile.revision()?;
        if table == rev.code_end()
            && bytes.len() == table + profile.metadata_size
            && hash == profile.original
        {
            let valid = descriptor
                .as_ref()
                .is_some_and(|d| d.check_plain(&bytes, profile).is_ok());
            return Ok((
                bytes,
                rev,
                Report {
                    strategy: "plain",
                    ignored_metadata: metadata.is_some() && !valid,
                    hooks: 0,
                },
            ));
        }
    }
    for profile in &catalog {
        let rev = profile.revision()?;
        let length = rev.code_end() + profile.metadata_size;
        let pin = &profile.original;
        let Some(extra) = bytes
            .len()
            .checked_sub(length)
            .filter(|&n| (1..=MAX_EXTRA).contains(&n))
        else {
            continue;
        };
        let section = if table == rev.code_end() + extra {
            rev.code_end()..table
        } else if table == rev.code_end() {
            length..bytes.len()
        } else {
            continue;
        };
        if let Some(d) = &descriptor {
            let verified = d
                .decode(&bytes, &hash, section.clone(), pin)
                .and_then(|plan| plan.restore(&bytes, rev, pin))
                .and_then(|raw| {
                    if d.schema == SCHEMA {
                        d.check_regions(&raw, profile)?;
                    }
                    Ok(raw)
                });
            if let Ok(raw) = verified {
                return Ok((
                    raw,
                    rev,
                    Report {
                        strategy: "metadata",
                        ignored_metadata: false,
                        hooks: d.edits.len(),
                    },
                ));
            }
        }
        let normalize = |plan: Plan, strategy| {
            let hooks = plan.edits.len();
            plan.restore(&bytes, rev, pin).map(|raw| {
                (
                    raw,
                    rev,
                    Report {
                        strategy,
                        ignored_metadata: metadata.is_some(),
                        hooks,
                    },
                )
            })
        };
        match dynamic(&bytes, section.clone()).and_then(|p| normalize(p, "dynamic")) {
            Ok(known) => return Ok(known),
            Err(err) => log::debug!("dynamic rewind: {err:#}"),
        }
        if let Ok(known) = fallback(&bytes, section).and_then(|p| normalize(p, "fixed")) {
            return Ok(known);
        }
    }
    bail!("E207 无法验证 Sakura.hcb 或其中的第三方回跳指令。请核对版本，或使用对应版本的普通脚本。")
}

pub(super) fn read(root: &std::path::Path) -> Result<(Vec<u8>, ScriptRevision, Report)> {
    let mut bytes = vec![];
    std::fs::File::open(root.join("Sakura.hcb"))
        .context("E201 找不到 Sakura.hcb")?
        .take((super::ORIGINAL_LENGTH + MAX_EXTRA + 1) as u64)
        .read_to_end(&mut bytes)?;
    let descriptor = match std::fs::File::open(root.join("Sakura.hcb.rfvp-rewind.json")) {
        Ok(file) => {
            let mut v = vec![];
            if file.take(MAX_META + 1).read_to_end(&mut v).is_err() {
                v.clear();
            }
            Some(v)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => Some(vec![]),
    };
    inspect(bytes, descriptor.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn regions(raw: &[u8]) -> Value {
        let g = layout::resolve(raw).unwrap().rewind.unwrap();
        let log = g.log.unwrap();
        let span = |lo: usize, hi: usize| {
            json!({"start":format!("0x{lo:X}"),"end":format!("0x{hi:X}"),
            "sha256":digest(&raw[lo..hi]).unwrap()})
        };
        json!({"file":"Sakura.hcb","algorithm":"sha256","regions":{
            "dialogue":span(g.rows[0]-309,g.rows[0]-309+3924),
            "history":span(log.hits[0]-0x353,log.click+0x80),
            "metadata":span(target_of_header(raw),raw.len())}})
    }

    #[test]
    fn sakura_rejects_malformed_inputs() {
        for n in 0..32 {
            assert!(inspect(vec![255; n], Some(b"{}")).is_err());
        }
        assert!(inspect(vec![0; super::super::ORIGINAL_LENGTH + MAX_EXTRA + 1], None).is_err());
        assert!(identifier("1.06-pre+1") && !identifier("../invalid"));
        assert_eq!(
            native_digest(&vec![(0x1234, vec![8, 8, 3, 26, 0])]).unwrap(),
            digest(&[52, 18, 0, 0, 5, 8, 8, 3, 26, 0]).unwrap()
        );
    }

    #[test]
    fn sakura_profiles_and_external_maps() {
        let profiles = profiles().unwrap();
        for (i, p) in profiles.iter().enumerate() {
            assert!(profiles[..i]
                .iter()
                .all(|q| q.game != p.game && q.original != p.original));
            assert_eq!(p.file, "Sakura.hcb");
            assert_eq!(p.original.len(), 64);
            assert!(p
                .original
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
            assert!(p.revision().is_ok());
        }
        // Optional cross-check against descriptors emitted by rewind_map.py,
        // in the same order as the two local HCB fixture lists.
        let Some(dir) = std::env::var_os("SAKURA_REWIND_MAPS") else {
            return;
        };
        for (kind, var) in [
            ("plain", "SAKURA_SCRIPT_ROOTS"),
            ("legacy", "SAKURA_LEGACY_HCBS"),
        ] {
            for (i, path) in std::env::split_paths(&std::env::var_os(var).unwrap()).enumerate() {
                let file = if kind == "plain" {
                    path.join("Sakura.hcb")
                } else {
                    path
                };
                let map = std::path::Path::new(&dir).join(format!("{kind}{i}.json"));
                let payload = std::fs::read(&map).unwrap();
                let (raw, revision, report) =
                    inspect(std::fs::read(file).unwrap(), Some(&payload)).unwrap();
                assert!(!report.ignored_metadata, "{map:?}");
                assert_eq!(
                    report.strategy,
                    if kind == "plain" { "plain" } else { "metadata" }
                );
                let p = profiles
                    .iter()
                    .find(|p| p.revision().unwrap() == revision)
                    .unwrap();
                assert_eq!(p.original, digest(&raw).unwrap());
            }
        }
    }

    #[test]
    fn sakura_plain_descriptor() {
        let Some(roots) = std::env::var_os("SAKURA_SCRIPT_ROOTS") else {
            return;
        };
        for root in std::env::split_paths(&roots) {
            let raw = std::fs::read(root.join("Sakura.hcb")).unwrap();
            let hash = digest(&raw).unwrap();
            let game = profiles()
                .unwrap()
                .into_iter()
                .find(|v| v.original == hash)
                .unwrap()
                .game;
            let mut m = json!({"schema":SCHEMA,"kind":"plain","game":game,"script_version":format!("sha256-{}",&hash[..16]),
                "script_regions":regions(&raw),"hash":hash,"original":hash,"size":raw.len(),"start":0,"length":0,
                "edits":[],"targets":[],"implementation":{"id":"test","version":"1"}});
            let report = inspect(raw.clone(), Some(m.to_string().as_bytes()))
                .unwrap()
                .2;
            assert_eq!(report.strategy, "plain");
            assert!(!report.ignored_metadata);
            m["script_regions"]["regions"]["dialogue"]["sha256"] = json!("bad");
            assert!(
                inspect(raw, Some(m.to_string().as_bytes()))
                    .unwrap()
                    .2
                    .ignored_metadata
            );
        }
    }

    #[test]
    fn sakura_legacy_and_v1_to_v3() {
        let Some(files) = std::env::var_os("SAKURA_LEGACY_HCBS") else {
            return;
        };
        for path in std::env::split_paths(&files) {
            let b = std::fs::read(path).unwrap();
            let (raw, rev, report) = inspect(b.clone(), None).unwrap();
            assert_eq!((report.strategy, report.hooks), ("dynamic", 11));
            let start = rev.code_end();
            let end = target_of_header(&b);
            let plan = dynamic(&b, start..end).unwrap();
            let game = profiles()
                .unwrap()
                .into_iter()
                .find(|v| v.revision().unwrap() == rev)
                .unwrap()
                .game;
            let pin = digest(&raw).unwrap();
            if rev == ScriptRevision::Original {
                assert_eq!(
                    fallback(&b, start..end)
                        .unwrap()
                        .restore(&b, rev, &pin)
                        .unwrap(),
                    raw
                );
            }
            let mut edits = plan.edits;
            edits.sort_by_key(|p| p.0);
            let hooks = jump_sites(&b, start..end).unwrap();
            let pairs: Vec<_> = edits
                .iter()
                .map(|(pc, v)| {
                    (
                        *pc,
                        v.iter().map(|c| format!("{c:02x}")).collect::<String>(),
                    )
                })
                .collect();
            let mut m = json!({"hash":digest(&b).unwrap(),"original":pin,"size":raw.len(),"start":start,"length":end-start,"edits":pairs});
            for version in 1..=3 {
                m["schema"] = json!(format!("rfvp-rewind/{version}"));
                if version == 2 {
                    m["implementation"] = json!({"id":"test","version":"1.06"});
                    m["targets"] = json!(hooks);
                    m["native_sha256"] = json!(native_digest(&edits).unwrap());
                    m["block_sha256"] = json!(digest(&b[start..end]).unwrap());
                }
                if version == 3 {
                    m["kind"] = json!("hcb");
                    m["game"] = json!(game);
                    m["script_version"] = json!(format!("sha256-{}", &pin[..16]));
                    m["script_regions"] = regions(&raw);
                }
                let (restored, _, report) =
                    inspect(b.clone(), Some(m.to_string().as_bytes())).unwrap();
                assert_eq!(report.strategy, "metadata", "v{version}");
                assert_eq!(restored, raw);
            }
            for key in [
                "hash",
                "original",
                "script_version",
                "block_sha256",
                "native_sha256",
                "game",
                "kind",
            ] {
                let mut bad = m.clone();
                bad[key] = json!("plain");
                let report = inspect(b.clone(), Some(bad.to_string().as_bytes()))
                    .unwrap()
                    .2;
                assert!(report.ignored_metadata && report.strategy == "dynamic");
            }
            // Move the insertion after the syscall table, updating its own
            // branch references. Neither physical placement changes save PCs.
            let mut appended = [&b[..start], &b[end..], &b[start..end]].concat();
            appended[..4].copy_from_slice(&(start as u32).to_le_bytes());
            let delta = raw.len() - start;
            let mut pc = 4;
            while pc < appended.len() {
                if pc == start {
                    pc = raw.len();
                }
                if matches!(appended[pc], 2 | 6 | 7) {
                    let dest = target(&appended, pc);
                    if (start..end).contains(&dest) {
                        appended[pc + 1..pc + 5]
                            .copy_from_slice(&((dest + delta) as u32).to_le_bytes());
                    }
                }
                pc = layout::next(&appended, pc).unwrap();
            }
            let (restored, _, report) = inspect(appended, None).unwrap();
            assert_eq!(report.strategy, "dynamic");
            assert_eq!(restored, raw);
            let mut bad = b.clone();
            bad[hooks[0].0] = 2;
            assert!(inspect(bad, Some(m.to_string().as_bytes())).is_err());
            let mut bad = b;
            bad[30] ^= 1;
            assert!(inspect(bad, None).is_err());
        }
    }
}
