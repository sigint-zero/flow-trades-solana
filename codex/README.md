# Flow — Codex

The shared, highest-level spec of Flow: what each part of the system must do, and why.

This is what an engineer — or an engineer's agent — reads before touching a component. It is not API
documentation and not a changelog. Start at the picture below and follow the links down: every
product and component folder has a README with its own picture and a navigation table, and every
spec folder has a `SPEC.md` and, where it is worth drawing, an `ARCHITECTURE.md`.

**This README is the format. It is binding. A file that does not match it is wrong and gets fixed.**

## The picture

Flow is DEX trading on Solana and EVM chains: it watches every swap on chain, prices tokens, and
buys and sells for users on triggers they set. It ships as two products that share a purpose, the
on-chain routers and one swap core library per chain family, but no running service.

```text
 ┌──────────────────────────────────────── chains ─────────────────────────────────────────┐
 │  Solana: DEX programs · router-solana            EVM: DEX pools · router-evm            │
 └────┬──────────────▲───────────────────────────────┬──────────────▲──────────────────────┘
      │ (1) blocks,  │ (2) signed swaps              │ (5) blocks,  │ (6) unsigned swaps,
      │     shreds   │     through the router        │     logs     │     signed by the user
 ┌────▼──────────────┴──────────────────────┐   ┌────▼──────────────┴──────────────────────┐
 │ managed — Flow runs it, holds the keys   │   │ open-source — an integrator runs it      │
 │                                          │   │                                          │
 │  data-plane ──(3) RPC, streams──┐        │   │  trades-solana ──► router-solana         │
 │                                 ▼        │   │  trades-evm    ──► router-evm            │
 │  sol-daemon    evm-daemon per chain      │   │     ▲                                    │
 │     ▲   both use trading-core            │   │     │ (7) /quote, /swap, /swap-stream    │
 │     │ (4) gateway: one API, one identity │   │     │                                    │
 │  web-app, telegram-bot ◄── users         │   │  integrators' apps and bots              │
 └──────────────────────────────────────────┘   └──────────────────────────────────────────┘
```

1. The managed daemons follow each chain on Flow's RPC, or on Flow's own data plane.
2. The Solana daemon and each EVM chain's daemon sign and submit swaps from users' custodial
   wallets, through their chain's Flow router.
3. The data plane rebuilds Solana blocks from shreds and serves them to Flow's consumers.
4. Users drive both daemons from the web app or the one Telegram bot, through the gateway.
5. The open-source servers follow each chain on the integrator's own RPC.
6. They return unsigned swaps for the integrator's user to sign; every swap passes through its
   chain's Flow router, router-solana or router-evm.
7. Integrators call the quote, swap and swap-stream interfaces.

## Navigation

| Product | What it is | Start here |
|-|-|-|
| [HIGH-LEVEL-SPEC.md](HIGH-LEVEL-SPEC.md) | What binds both products | Before writing or changing any spec |
| [managed](managed/) | The custodial service. Flow runs the daemons, holds each user's keys, and trades for users who drive it from a web app or a Telegram bot through one gateway | [managed/README.md](managed/README.md) |
| [open-source](open-source/) | Self-hosted swap APIs and swap streamers. An integrator runs one binary against their own RPC, gets quotes and unsigned transactions, and signs them themselves; a Flow router takes the protocol fee on every swap | [open-source/README.md](open-source/README.md) |

## Components

| Product | Component | What it is | Code |
|-|-|-|-|
| managed | [trading-core](managed/trading-core/) | The one copy of the order model and order math both daemons call: types, transitions, validation, triggers, exits, positions, risk limits, gate and floor | `trueoriginlabs/flow-backend-v2-solana` (`shared/trading-core`) |
| managed | [gateway](managed/gateway/) | The one public HTTP and websocket surface (flow-api) and the one identity, in front of every chain daemon | `trueoriginlabs/flow-backend-v2-solana` (`api/`, `shared/api-core`, `shared/storage-core`) |
| managed | [sol-daemon](managed/sol-daemon/) | The Solana daemon: ingestion, the chain API, order monitors and execution in one process | `trueoriginlabs/flow-backend-v2-solana` (`sol/`) |
| managed | [evm-daemon](managed/evm-daemon/) | The EVM daemon, one chain per process: ingestion, market data, the order lifecycle and swap execution behind its gate | `trueoriginlabs/flow-backend-v2-solana` (`evm/`) |
| managed | [telegram-bot](managed/telegram-bot/) | The one Telegram bot for every chain (flow-tg), a client of the gateway | `trueoriginlabs/flow-backend-v2-solana` (`tg/`) |
| managed | [web-app](managed/web-app/) | The trading web app users drive the Solana daemon through | `trueoriginlabs/flow-trading-fe-v2` |
| managed | [data-plane](managed/data-plane/) | A non-voting Solana node that rebuilds and verifies blocks from Turbine and serves RPC, websocket and gRPC streams | `trueoriginlabs/solana-lite-client` |
| managed | [observability](managed/observability/) | How every managed process is measured and held to latency, CPU and memory budgets, at run time and before merge | `trueoriginlabs/flow-backend-v2-solana` (`shared/obs-core`, `perf/`) |
| open-source | [trades-solana](open-source/trades-solana/) | Solana swap API and swap streamer | `sigint-zero/flow-trades-solana` |
| open-source | [router-solana](open-source/router-solana/) | The on-chain Solana router program every Solana swap passes through | `sigint-zero/flow-router-solana` |
| open-source | [trades-evm](open-source/trades-evm/) | EVM swap core library, swap API and swap streamer | `trueoriginlabs/flow-trades-evm` |
| open-source | [router-evm](open-source/router-evm/) | The EVM router contract every EVM swap passes through | `trueoriginlabs/flow-router-evm` |
| open-source | docs-site | Public landing page and docs for trades-solana; describes, never defines, behaviour | `sigint-zero/flow-trades.github.io` |

## Repository layout

```
README.md                                                   this file: format, picture, navigation
HIGH-LEVEL-SPEC.md                                          what binds both products
<product>/README.md                                         the product's picture and navigation
<product>/HIGH-LEVEL-SPEC.md                                what binds every component of the product
<product>/<component>/README.md                             the component's picture and navigation
<product>/<component>/HIGH-LEVEL-SPEC.md                    what binds its specs, when it has several
<product>/<component>/<spec>/SPEC.md                        exactly one per spec, always present
<product>/<component>/<spec>/ARCHITECTURE.md                the spec's architecture in one diagram, zero or one
<product>/<component>/<spec>/research/YYYY-MM-DD-<slug>.md  research, zero or more
```

Rules:

1. One folder per product, `managed` or `open-source`, and one folder per component inside it, named
   in lowercase kebab-case. Both match a row in the table above. A component folder contains one
   subfolder per spec — lowercase kebab-case, 2–4 words, naming the area the spec covers:
   `swap-execution`. A product or component folder holds its `README.md`, its `HIGH-LEVEL-SPEC.md`
   where rule 49 requires one, and its subfolders, and nothing else.
2. **`research/` is the only subfolder of a spec folder.** A spec folder contains `SPEC.md`; once
   there is research, a `research/` folder; and, when the spec's structure is worth drawing, an
   `ARCHITECTURE.md` holding one diagram of that spec's parts and the flows between them. Nothing
   else, and no nesting inside `research/`.
3. `<slug>` is lowercase kebab-case, 2–5 words, naming the subject — not the verdict.
   `2026-10-03-order-double-execution.md`, not `2026-10-03-we-must-add-cas.md`.
4. The date in a research filename is the date the research was written and never changes, even if
   the file is later edited.
5. Nothing else lives in this repo. No images, no code, no exports, no `docs/`.

---

## `SPEC.md`

The current, binding description of one spec — one coherent area of one component. Present tense.
Overwritten in place as the system changes — it describes what is true now, never how it got here.

### Template

```markdown
# <Product> — <Component> — <Spec>

**Repo:** `<org/repo>`
**Owner:** <name>
**Updated:** <YYYY-MM-DD> · verified against `<repo>@<commit>`

## What it is

## Business rules

## Boundaries

## Edge cases

## Open questions

## Decisions

## Research
```

### Rules

6. **All seven headings are present, in that order, always** — including empty ones. A reader must be
   able to find a section without checking whether it exists.
7. No heading is added, removed, renamed or reordered. `###` subheadings are allowed inside
   *Business rules* only.
8. The three header fields sit directly under the title, in that order, as shown. `verified against`
   is optional; use it when the spec was checked against a specific commit.

### `## What it is`

9. Two to four sentences. What this area of the component does and who it serves. No history, no
   roadmap.

### `## Business rules`

10. Numbered `R1.`, `R2.`, … one per rule, continuous through the whole file including across any
    `###` groupings, and in numeric order down the file.
11. **A rule number is permanent.** Never renumber, never reuse. A retired rule stays in place,
    struck through, with what retired it:
    `~~R14.~~ Retired 2026-08-09 — superseded by R31.`
12. One rule states one requirement, in one to three sentences, in the present tense, about required
    behaviour. Not implementation, not rationale — rationale belongs in *Decisions*.
13. Rules are cited elsewhere as `<product>/<component>/<spec>.R<n>` —
    `managed/sol-daemon/swap-execution.R12` — in PRs, tests, issues and prompts. This is the whole
    point of numbering them. Rule numbers are local to their spec; within a file, or where the spec
    is unambiguous, plain `R12` suffices.
14. A rule states what the system is required to do. Where the code is known not to do it, the rule
    stands and the gap is an open question naming where the code departs, so that a reader never
    mistakes a defect for a requirement or a requirement for a fact.

### `## Boundaries`

15. What this component consumes and exposes, and who is on the other end. A table with an explicit
    direction column is preferred. Names and shapes, not signatures.

### `## Edge cases`

16. A two-column table, `| Condition | Behaviour |`. One row per case. Cite the governing rule where
    one exists: `Refund the purchaser in full (R14)`.

### `## Open questions`

17. Unresolved things a reader must know are unresolved. Numbered list, at most four lines each:
    the gap, one `file:line` where the code departs if there is one, and what the answer would
    change. When answered, it is deleted and becomes a rule, a decision, or both. Never keep an
    answered question struck through.

### `## Decisions`

18. One line each, **newest first**:
    `- **YYYY-MM-DD** — <what was decided and why in one or two sentences>. → R<n>`
19. The `→ R<n>` pointer is present when the decision produced or changed a rule, absent otherwise.
20. Decision lines are append-only. Never edit or delete one; supersede it with a newer line.

### `## Research`

21. One line per research file in `research/`, **newest first**:
    `- [YYYY-MM-DD — <title>](research/YYYY-MM-DD-<slug>.md) — <by> — <status>`
22. `<by>` and `<status>` are the research file's own, restated. Every file in `research/` appears
    here; a file not listed here is invisible and does not count.

---

## `ARCHITECTURE.md`

23. Titled `# <Product> — <Component> — <Spec> — Architecture`, then two to four sentences on what is
    drawn, ending: `Behaviour is bound by SPEC.md; this file only draws it.`
24. `## The picture` holds one fenced `text` diagram drawn in box-drawing characters. Arrowheads show
    the direction data or transactions move; each arrow carries a flow number in parentheses.
25. `## The flows` lists the numbered flows, each one to three sentences, each citing the rules it
    draws. A flow that cites no rule draws something the spec does not require, and either the spec
    gains the rule or the flow goes.

---

## Research files

Dated, standalone investigations. Past tense. **Never binding** — a research file describes what was
found and what is proposed, never what the system must do. Rules only become binding by being written
into `SPEC.md`.

### Template

```markdown
# Research — <title>

**Date:** <YYYY-MM-DD>
**By:** <engineer> <(agent)>
**Status:** <open | adopted (R<n>–R<n>) | rejected | superseded by <filename>>
**Question:** <one sentence, ending in a question mark>

## TL;DR

## Findings

## Proposed rules

## Open questions
```

### Rules

26. The four header fields sit directly under the title, in that order, as shown.
27. **`By` names the engineer who is accountable for the research**, not the tool that typed it. When
    an agent did the work, the engineer who directed it is still the name, and the agent goes in
    parentheses after it: `aron (Claude)`. If two engineers worked on it, both are named.
28. `Status` is exactly one of these four strings, with its parenthetical filled in:

    | Status | Meaning |
    |-|-|
    | `open` | Nothing adopted yet. The default on the day it is written. |
    | `adopted (R<n>–R<n>)` | Some or all of it is now in `SPEC.md` at those rule numbers. |
    | `rejected` | Considered and declined. The file stays — the reasoning is the value. |
    | `superseded by <filename>` | A later research file replaced it. |

29. **`## TL;DR` is first, and it stands alone.** A reader who stops there understands the whole
    document: the answer to the header question, how the thing would work, what it rests on, and what
    is still undecided. Plain language, short sentences, ordinary words for technical ideas. Plain is
    not vague: it is accurate and specific. A numbered walk-through of the mechanism belongs here, not
    below. Aim for 200–400 words.
30. `## Findings` carries the reasoning and evidence. `###` subheadings are allowed here, and only
    here. Say how something was established — measured live, read from source, or reasoned — whenever
    a reader could otherwise mistake a guess for a fact.
31. `## Proposed rules` are numbered `P1.`, `P2.`, … These ids are **local to the file**. On adoption
    they are rewritten as `R<n>` in `SPEC.md`; the `P` ids in the research file are left untouched,
    and the header status records where they landed.
32. `## Open questions` are the decisions that gate acting on this research. Numbered. Each says what
    the answer would change.
33. Two optional sections may be added, in this order, between *Proposed rules* and *Open questions*:
    `## Boundaries` and `## Edge cases`, following the same rules as their `SPEC.md` counterparts,
    except that edge-case rows cite `P<n>` rather than `R<n>`.
34. No other sections. In particular a research file has **no `## Decisions`** — decisions live in
    `SPEC.md`.
35. A research file is never edited after its status leaves `open`, apart from the status line itself.

---

## Conventions that apply everywhere

36. **Live values are never written down.** Anything an operator can change without a release — an
    on-chain address or role, a config value, a dashboard setting — is described as a rule with its
    bounds and the place it is set, never as its current value. Limits compiled into a release are
    stated, because they change only with the code; so is a compiled-in default, named as the default
    together with the key that overrides it.
37. **Say what is true now, not what changed.** "The engine records every violation", never "we
    changed the engine to record". Change belongs in *Decisions*, one line.
38. **Plain prose.** No bold-as-emphasis scattered through sentences, no emoji, no `---` separators
    inside a document, no decorative headings. Tables for anything with more than two dimensions.
39. **Cite rules, don't restate them.** If a fact is already `R12`, write `(R12)`. Across specs, cite
    the full path.
40. **Every file is readable end to end in one sitting, and every line earns its place.** A
    `SPEC.md` aims under 300 lines; past ~400 it is describing more than one spec and is split into
    sibling folders. No line restates another, and no rule carries implementation detail a reader
    of the code would find there anyway.
41. **Behaviour changes and the spec changes in the same PR.** A PR that changes what the system does
    cites the rule it implements, or adds/amends one.
42. **The two products stay apart.** Neither product's spec describes the other's behaviour; where
    they touch the same thing — the routers, a shared data source — each cites the other. The
    managed product never assumes an open-source binary is running, and the reverse.
43. **Money paths are named.** A rule that governs when funds move, how much, or to whom says so in
    its own words — "submits", "signs", "charges" — never hides it behind "processes" or "handles".

---

## Folder READMEs

Every product and component folder has a `README.md` that shows what is at that level and where to go
next. Each level draws only its own parts: the root draws products, a product draws its components,
a component draws its specs, and a spec's `ARCHITECTURE.md` draws its internals.

### Template

```markdown
# <Product> — <Component>

<What it is: two to four sentences.>

## The picture

## The flows

## Navigation
```

### Rules

44. The title is `# <Product>` for a product folder and `# <Product> — <Component>` for a component
    folder, followed by two to four sentences on what it is and who it serves.
45. `## The picture` holds one fenced `text` diagram in box-drawing characters. A product's diagram
    draws its components and what lies just outside them; a component's draws its specs as areas
    and the neighbouring components it talks to. Arrowheads show the direction data or
    transactions move, and each arrow carries a flow number in parentheses.
46. `## The flows` lists the numbered flows, one sentence each, each naming the spec that binds it:
    `managed/sol-daemon/swap-execution`. A README states no requirement of its own; it only points.
47. `## Navigation` is a table, `| Folder | Covers | Read it when |`, with one row per subfolder, linked.
    Where the folder has a `HIGH-LEVEL-SPEC.md`, the first row links it. A component's table also
    gives each spec's rule count, so a reader can see its weight.
48. A folder README stays under 80 lines. When a component or spec is added, renamed or removed, the
    READMEs above it change in the same PR.

---

## `HIGH-LEVEL-SPEC.md`

The binding top of a level: what it owns, how its parts divide the work, and the principles every
spec below it obeys. Specs are written and reviewed against it; a spec that contradicts it is wrong,
or the high-level spec changes first, in the same PR. The README shows a level; this file governs
it.

### Template

```markdown
# <Flow | Product | Product — Component> — High-Level Spec

**Repo:** `<org/repo>`, …
**Owner:** <name>
**Updated:** <YYYY-MM-DD> · verified against `<repo>@<commit>`, …

## Role and boundary

## Parts

## Data ownership

## Principles

## Build order and status

## Open questions

## Decisions
```

### Rules

49. The root, each product folder, and each component folder with more than one spec has a
    `HIGH-LEVEL-SPEC.md`. A component with one spec has none: its `SPEC.md` is its top.
50. All seven headings are present, in that order, always. `## Role and boundary` says in at most
    six sentences what this level owns and what it never does. `## Parts` is a table, one row per
    component or spec below, saying what each owns, linked. `## Data ownership` names every store
    the level touches and its single writer.
51. `## Principles` are numbered `H1.`, `H2.`, … and follow the rules for business rules (10–12, 14):
    permanent numbers, one requirement each, present tense, a known gap kept as an open question.
    A principle binds every spec below it and is cited as `<level>.H<n>`: `managed.H3`,
    `managed/sol-daemon.H2`, `flow.H1` for the root. It states only what holds across more than
    one part; anything owned by one spec belongs in that spec.
52. `## Build order and status` says what is built, what is next and in what order, with a
    checkpoint for each step: what proves it done. Present tense, no history.
53. `## Open questions` and `## Decisions` follow rules 17–20.
54. A `HIGH-LEVEL-SPEC.md` stays under 200 lines. It draws no diagram; it points at the README's.

---

## Designing and approving a change

The codex is where a change is designed and approved before or alongside the code that makes it.

55. A change to required behaviour starts as a research file with status `open`: the problem as found,
    the design, proposed rules, and the evidence, which for a defect fix includes a test that fails
    on the current code and passes on the fix.
56. The owner approves a design by adopting its proposed rules into `SPEC.md`: the research status
    becomes `adopted (R<n>–R<n>)`, the decision line is written, and any open question the change
    answers is deleted once the fix is merged. A design the owner declines is marked `rejected`.
57. Code that changes required behaviour cites the rule numbers it implements in its commit message,
    and lands no earlier than the rules it implements.
