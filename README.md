# selpa-aion

What binds a California **SELPA** — a Special Education Local Plan Area —
assembled from federal and state law into one cryptographically signed
[`.aion`](https://crates.io/crates/aion-context) chain.

> **Not legal advice, and not affiliated with the California Department of
> Education, the Legislative Counsel of California, or the U.S. Department of
> Education.** Obligations are machine-derived from statutory and regulatory
> prose. A signature here proves what was read and who signed for it, never
> that the reading was right. See [What this is not](#what-this-is-not).

Different from its siblings in one way that shapes everything: those answer
*what does this programme require*. A SELPA is an **entity**, so this answers
**what binds this one** — which means the applicability layer is the product,
not an afterthought.

## The family

Three repositories, one pattern: watch an authoritative machine-readable
source, detect *real* change, and emit a signed `.aion` chain that says what
was required on a date and who signed for it.

| repository | corpus | pin | change gate |
|---|---|---|---|
| [`fedramp-aion`](https://github.com/aion-context/fedramp-aion) | FedRAMP rules, package schemas, marketplace, NIST 800-53, CISA KEV | upstream commit SHA | content digest, with volatile fields projected away |
| [`aion-doe`](https://github.com/aion-context/aion-doe) | **34 CFR** — all of Title 34, Education | eCFR **date** (byte-stable) | eCFR's own amendment ledger |
| [`selpa-aion`](https://github.com/aion-context/selpa-aion) | **Cal. Educ. Code Part 30** — special education | leginfo biennium archive | `LAW_SECTION_TBL` effective dates |

All three are built on [`aion-context`](https://github.com/aion-context/aion-context),
which defines the `.aion` format.

**They are not independent.** `selpa-aion` and `aion-doe` describe two halves of
the same duties, and the statute makes the connection itself — Cal. Educ. Code
§ 56341(c) cites *"Sections 300.308 and 300.310 of Title 34 of the Code of
Federal Regulations"* in its own text. 96 of Part 30's 401 sections cite federal
law by number, and those citations are carried inside `selpa-aion`'s signed
payload so the join is signed rather than re-derived by whoever reads it.

```
                       aion-context  (the .aion format)
                              │
        ┌─────────────────────┼─────────────────────┐
        │                     │                     │
  fedramp-aion           aion-doe  ◄────cites──  selpa-aion
   (federal cloud      (34 CFR, incl.            (Cal. Educ. Code
    authorization)      IDEA Parts B & C)         Part 30)
```

## The stack a SELPA actually sits under

| layer | source | state |
|---|---|---|
| IDEA Part B — 34 CFR 300 | eCFR | **read**: 294 sections, 2,170 paragraphs, 1,338 obligation atoms |
| IDEA Part C — 34 CFR 303 | eCFR | **read**: 179 sections, 1,285 paragraphs, 776 atoms |
| FERPA — 34 CFR 99 | eCFR | **read**: 33 sections |
| EDGAR — 34 CFR 76, 77 (a SELPA is a subgrantee) | eCFR | **read**: 118 sections |
| **Cal. Educ. Code Part 30 §§ 56000–56865** | leginfo bulk data | **read**: 401 operative sections |
| 5 CCR §§ 3000–3089 | — | **no machine-readable source**, see below |
| IDEA § 618 data | data.ed.gov CKAN | 47 datasets, LEA-level, CSV |
| SELPA roster (~136) | CDE | HTML table only |

The federal half is already ingested and signed by `aion-doe`. What this repo
adds is the California half, and the join between them — which the statute
makes for you: Ed Code § 56341(c) cites *"Sections 300.308 and 300.310 of Title
34 of the Code of Federal Regulations"* in its own text.

## Reading a 1.16 GB archive a few kilobytes at a time

California publishes its legislative data as one archive per biennium. The
2025–26 file is **1.16 GB** and is rebuilt daily. Downloading it to read 401
sections of the Education Code would be absurd, and it is unnecessary — the
server sends `Accept-Ranges: bytes`.

So the reader walks the archive backwards the way the ZIP format is designed to
be walked: the end-of-central-directory record sits in the last bytes and names
the central directory, which names every member's offset, size and compression
method. Three range requests locate any member; a fourth fetches it.

```sh
selpa-aion status
```
```
pubinfo_2025.zip
  size          : 1162 MB
  etag          : "48a3f3a9-659c361688b00"
  last modified : Mon, 24 Aug 2026 04:25:48 GMT
  members       : 201657
  section table : 5.8 MB — 0.50% of the archive
  Ed Code Part 30 (special education): 401 operative sections
```

**201,657 members, and this touches four.** Everything else is bills, analyses
and votes.

Three traps, all found by running it:

- **`pubinfo_load.zip` looks like the entry point and is 0 bytes**, unchanged
  since 2021.
- **The daily files carry no law.** `pubinfo_daily_Mon.zip` is 1.05 GB, fresh
  yesterday, rotates by weekday — and holds bills only, with no
  `LAW_SECTION_TBL`. The biennium file is the one with the codes.
- **The archive is ZIP64.** 201,657 members overflow the classic 16-bit entry
  count, so the real figures live in a record the locator points back to.
  Reading the saturated values instead truncates the directory at 65,535
  entries — silently.

## The gate is a section table

`LAW_SECTION_TBL` holds every version of every section with the date it took
effect and a flag for whether it is operative. That is the same shape as eCFR's
amendment ledger, so the same architecture applies: compare dates, fetch only
what moved.

```sh
selpa-aion ledger --since 2024-01-01
```
```
Cal. Educ. Code Part 30 — 26 of 401 sections, effective on or after 2024-01-01
  2026-07-09  56836.146    Amended by Stats. 2026, Ch. 65, Sec. 126.   (AB 126)
  2026-01-01  56301        Amended by Stats. 2025, Ch. 579, Sec. 3.   (SB 373)
  2026-01-01  56325        Amended by Stats. 2025, Ch. 453, Sec. 2.   (AB 1412)
  2026-01-01  56364.3      Added by Stats. 2025, Ch. 560, Sec. 2.   (AB 560)
```

Richer than the federal ledger in one respect: it names **the bill** that caused
each change. And *operative* is not *newest* — a superseded version can carry a
later effective date than the one currently in force, so the active flag
decides, not the date.

## One section, 2,293 bytes

```sh
selpa-aion section 56341
```
```
Cal. Educ. Code § 56341
  effective : 2007-10-10
  history   : Amended by Stats. 2007, Ch. 454, Sec. 17.   Effective October 10, 2007.
  text cost : 2293 bytes fetched from a 1162 MB archive

  (a)            Each meeting to develop, review, or revise the individualized education…
  (b)            The individualized education program team shall include all of the foll…
    (b)(1)         One or both of the pupil's parents, a representative selected by a par…
    (b)(2)         Not less than one regular education teacher of the pupil, if the pupil…
    ⤷              The regular education teacher of an individual with exceptional needs…
    (b)(4)         A representative of the local educational agency who meets all of the…
      (b)(4)(A)      Is qualified to provide, or supervise the provision of, specially de…
```

The text is CAML, California's own XML: a flat run of `<p>` whose hierarchy
lives only in the designator opening each one — the same problem 34 CFR poses,
so [`paragraph.rs`](src/leginfo/paragraph.rs) is lifted from `aion-doe`
unchanged.

Two differences from the federal XML, both of which silently corrupt a reading
if missed. The designator is separated from its text by an `EnSpace` **element**
rather than a space, so without substituting one the two run together and the
designator stops being recognisable. And the payload is UTF-8 where the
surrounding dump is byte-oriented — decode it as Latin-1 and every apostrophe
becomes mojibake.

Two things the display gets right that a naive one would not. `§ 56341(d)(1)` is
published as a single paragraph opening `(d)(1)`; rendering only the last token
files it under `(c)`, which is a **wrong legal citation**. And § 56341(b)(2) is
written as two paragraphs, the second undesignated — both are `(b)(2)`, so the
continuation is marked `⤷` rather than printed as a second `(2)`.

A range that stops short parses cleanly right up to the cut and yields a section
quietly missing its tail, so a root element that opens must be seen to close.

## Obligations

The extractor is `aion-doe`'s, with California's vocabulary. That is not a
cosmetic swap:

```
Cal. Educ. Code Part 30 — 401 sections read
  paragraphs          : 2413
  unresolved sequences: 10 (0.41%)
  obligation atoms    : 1932 (1692 binding, 735 inherited, 51 definitions skipped)
  unclassified bearer : 738 (38.2%)
  ambiguous bearer    : 250 (12.9%) — the subject named more than one actor
  cite federal law    : 178
  force  : {"MAY": 234, "MUST": 1569, "MUST NOT": 123, "SHOULD": 6}
```

**`shall` is the workhorse.** Federal regulations were rewritten into `must`
decades ago; the Education Code was not. 1,569 MUST against 234 MAY — a reader
tuned on the CFR would report a body of law with almost no obligations in it.

**The actors are different people.** No Secretary, no institution. A local
educational agency, a SELPA, a county office, the State Board, the
Superintendent, an IEP team, a parent, a community advisory committee, a
program specialist, and — in California's own words — an *individual with
exceptional needs*.

**Disjunctive subjects are the limitation this corpus exposes.** § 56156 says
"a … regional center for the developmentally disabled, **or public agency**
shall …" — the duty falls on all of them, and nearest-the-modal can only report
one. Every such atom is flagged, 250 of 1,932, so the choice is visible rather
than trusted. Most of the 38.2% unclassified is genuinely impersonal — "nothing
in this section shall be construed", "these services" — where inventing an
actor would invent a duty.

## The join, which the statute makes for you

**178 atoms cite federal law in their own text**, and those citations are the
seam between this repo and `aion-doe`:

```
Cal. Educ. Code § 56040.3(a)    MUST   local educational agency   34 CFR 300.105
Cal. Educ. Code § 56040.6(a)(3) MUST   local educational agency   34 CFR 300.324
Cal. Educ. Code § 56040.6(d)    MUST   unclassified               20 U.S.C. 1400, 34 CFR 300.320, 34 CFR 300.328
Cal. Educ. Code § 56043(f)(2)   MUST   individual with exceptional needs  34 CFR 300.323
```

Each of those federal sections is already read, derived and signed by
`aion-doe`. One duty, two halves, and the state half names the federal one.

## The signed chain

```sh
selpa-aion keygen --key 1 --author 1 --keystore .keys --registry registry.json
selpa-aion plan                      # what would change; writes nothing
selpa-aion sync --report out/CHANGES.md
selpa-aion verify
```

```
Ed Code Part 30 genesis — 401 sections, 1932 obligations as of 2026-07-09
signed version 1 of selpa.aion — bundle 4a4fa08945928ca8
selpa.aion verified — chain version 1, Ed Code Part 30 as of 2026-07-09,
  401 sections, 1932 obligations, bundle 4a4fa08945928ca8
```

**The archive is rebuilt every morning whether or not a word of law changed.**
That is the trap the whole design is shaped around — the same one
`fedramp-aion` hits with a marketplace export rewritten nightly. So the
archive's identity is *recorded* in the payload and is never the gate: the
gate is the section ledger, and a run that finds no section moved commits
nothing, leaving the recorded identity as the one that actually produced the
text. A live incremental sync against a freshly rebuilt archive takes **6.5
seconds, reads no section, and signs nothing.**

Severity separates two things a digest cannot:

| severity | meaning |
|---|---|
| `major` | a section's **effective date** moved, or one was added or removed — the Legislature acted |
| `minor` | a section's **text** moved with no new effective date — a correction or republication |
| `metadata` | the archive was rebuilt and nothing in Part 30 moved |

Calling a correction an amendment would say the Legislature acted when it did
not, so the report keeps them in separate sections and names the bill —
`Amended by Stats. 2025, Ch. 579, Sec. 3. (SB 373)` — for the ones that are.

Incremental runs re-read a section only when its ledger row moved and carry the
rest forward from the previous signed version, and say how many they carried. A
correction that changed text without touching the ledger is invisible until the
next `--full` read — the same trade `aion-doe` makes, for the same reason.

## Resolving a duty to its federal half

The join is reachable from the signed chain, not only from prose:

```sh
selpa-aion federal 56341
```
```
1 section(s) of Ed Code Part 30 cite federal law, from signed bundle 4a4fa08945928ca8
resolve these against aion-doe: 34 CFR <part>.<section> → data/part-<part>.json

  Cal. Educ. Code § 56341    20 U.S.C. 1400, 34 CFR 300.308, 34 CFR 300.310
```

Take the part before the dot, read `data/part-300.json` in
[`aion-doe`](https://github.com/aion-context/aion-doe), and find the entry in
`sections[]` whose `identifier` matches:

```
34 CFR 300.308  Additional group members.        5 paragraphs
34 CFR 300.310  Observation.                     5 paragraphs
```

`--json` emits the same thing machine-readably, with the bundle digest it came
from. The two chains are signed independently and by design: **neither vouches
for the other**, and a joined answer is only as good as both signatures plus
that resolution step.

## Working offline

```sh
selpa-aion capture --out snapshots   # 401 sections, ~3 min, 2.0 MB on disk
selpa-aion sweep                     # derive across all of Part 30
selpa-aion sweep --unclassified      # subject phrases no pattern matched
selpa-aion sweep --bearer selpa      # atoms bound to one actor
```

`capture` costs 401 range requests, spaced. **2.0 MB on disk from a 1.16 GB
archive** — the whole of Part 30.

## What this is not

**Not legal advice, not a compliance determination, and not an IEP.** Nothing
here decides what a child is owed. That is the job of an IEP team under
34 CFR 300.321 and Ed Code § 56341, and it is a judgement about a specific
child that no program should be read as making.

**Not affiliated with, endorsed by, or connected to** the California Department
of Education, the Legislative Counsel of California, the U.S. Department of
Education, or any SELPA.

**A signature proves provenance, not correctness.** The chain proves what this
program read from a pinned archive and who signed for it. It does not prove the
reading was right, that the derived obligations are complete, or that a bearer
was correctly identified — 38.2% of subjects are unclassified and 12.9% name
more than one actor, and both figures are inside the signed payload precisely so
the artifact cannot be read as an authoritative index of California law.

**California's regulations are missing, and they matter.** 5 CCR §§ 3000–3089
implement special education between the Education Code and actual practice.
They are Westlaw-hosted and JS-gated, with no free machine-readable source. Any
answer here is therefore statute and federal regulation only, and says so.

**Statutory text is a reproduction.** The Education Code is published by the
Legislative Counsel; § 56341's text here is a copy at a pinned archive, not an
official edition, and the official source governs.

## Tests

```sh
cargo test          # no network
cargo clippy --all-targets
```

The suite builds a real zip byte by byte rather than mocking one, so the reader
is tested against the format — including the case where the local header's extra
field is a different length from the central directory's, which yields a member
shifted by four bytes and data that inflates to garbage rather than failing.

## Status

**Built.** The range reader, the section table, the CAML reader, obligation
derivation over all 401 sections, the federal join, and the signed chain with
incremental change detection over `LAW_SECTION_TBL` effective dates. 104 tests,
no network.

**Next.** Resolving the federal references against `aion-doe`'s derived atoms so
one duty reads as one duty rather than two half-descriptions; CI on a schedule
and releases, as the siblings have; and the applicability layer that turns all
of it into *what binds this SELPA* rather than what the law says in general.

## License

Dual-licensed under [MIT](LICENSE-MIT) **OR** [Apache-2.0](LICENSE-APACHE), at
your option. That covers the code, not the law: the Education Code and the CFR
are government edicts reproduced here, not works of authorship of this project.
