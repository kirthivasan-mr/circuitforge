# Proposed architecture and interface v0.1

An agent asks to move C21 to (155.5, 60) mm. The engine resolves one footprint, checks the revision and lock state, and tries the change in an isolated editor. The new short and broken connection stop publication. The engineer can inspect the failed preview without altering the source.

```mermaid
flowchart TD
  CLI[CLI JSON] --> Core
  MCP[MCP stdio] --> Core
  UI[Future desktop] --> Core
  Core[Rust typed commands and policy] --> State[Revision store and journal]
  Core --> Model[Read model and selectors]
  Core --> Adapter[KiCad adapter]
  Adapter --> Editor[Private PCB editor via IPC]
  Adapter --> Validator[CLI checks on disk copies]
  Validator --> Compare[Baseline comparison]
  Compare --> Core
  Core --> Output[Verified separate project]
```

## Ownership and workspace

| Proposed crate | Responsibility |
|---|---|
| circuitforge-core | Domain types, typed commands, selection, units, revision preconditions, transactions, comparison policy and backend traits. No process, UI or MCP assumptions. |
| circuitforge-kicad | Resolve an explicit release and document, manage isolated copies, invoke a narrow local Python IPC helper and CLI using argument arrays, normalize evidence. Probe supported operations on connect. |
| circuitforge-app | Assemble adapters, store manifests and a durable journal, own per-project write locks and recovery. Both transports use the same service logic. |
| circuitforge-cli and circuitforge-mcp | Parse arguments or tool calls, map to shared types, return the same result. Avoid separate editing implementations. |

Start with modules inside core for geometry and validation. Split crates when a second backend or build profile requires it. Use a process-independent transaction directory so successive CLI invocations can reopen staged state. Never persist an editor commit handle across calls. The editor owns transient geometry. The source manifest owns the starting revision. An exported copy becomes a new revision only after verification.

## Model

* Project holds a root-relative manifest of files, hashes, roles and resolved external dependencies. Revision covers sorted paths and content digests, with explicit length boundaries. Record tool build, rules, environment substitutions and library versions in a separate validation context digest.
* Document IDs scope UUIDs to a board or a sheet instance path. Components link symbol units and pins to footprint instances and numbered pads via explicit mappings. Allow multiple pads for a pin. Treat unresolved links as unknown. Never silently join on reference text or local numeric net codes.
* Board holds stackup, layers, closed outline loops and holes, footprint poses, pads, line and arc tracks, vias, zones, keepouts and rule sources. Distinguish intended net membership from connected copper islands. Preserve unsupported objects in the backing document. Reject edits whose effects cannot be bounded.
* Use signed i64 nanometres internally, checked arithmetic and widened products. Expose integer coordinates within the JSON safe range and reject overflow. Angles are integer microdegrees in the adapter's documented KiCad board convention. Use absolute board coordinates, x right and y down. Verify rotations and back-side mirroring with fixtures before enabling them. Keep local pad positions and transforms distinct.
* Select by exact ID for writes. Queries can filter by reference, net, layer, kind or rectangle. Return UUID-sorted pages tied to a revision. A write resolving zero or multiple objects fails with candidate IDs. Reject locked targets. No implicit track dragging or rerouting.

## Transaction protocol

1. Open a saved project under an allowed root. Reject ambiguous editor sessions, source aliases, escaping links, missing required dependencies and unsaved state that cannot be captured consistently. Keep the original read-only. Hash before and after copying into a new private directory. A disk digest cannot see unsaved GUI work, so label the input as the saved revision and never write back to the live session.
2. Inspect and record capabilities. Save a control through the same editor and compare with the input for migrations, changed identifiers, settings and connectivity. Check the native file baseline too. Block unsupported or unexplained semantic changes. Preserve every required relative dependency in a fresh manifest.
3. Resolve the typed batch against the revision. Record intent and request digest, then begin a short IPC commit on the private board. Drop on failure. Push only to the disposable editor, save a candidate to a unique path and reopen it. A KiCad push is tentative from CircuitForge's perspective. No long-lived commit spanning agent turns.
4. Compare control and candidate semantically. Check the requested pose, unchanged other objects, pad mappings and project settings. Validate both using the same CLI build, flags and rules. Present a preview with before/after, affected objects, findings and the candidate digest. Never validate the saved original as a substitute for the proposed state.
5. On explicit commit, verify preview digest, authorization, source revision, candidate bytes, context and destination again. Acquire the project write lock, journal intent and publish a complete staged directory with a same-volume no-replace rename where supported. Refuse collisions, cross-volume promotion and ambiguous outcomes. Verify readback before marking committed. Sensitive actions require host approval bound to that digest.
6. Abort discards the private transaction. Undo creates another copy from an immutable checkpoint. On restart reconcile journal and destination hashes. Return a prior receipt for a matching request ID and payload. A reused ID with changed content fails. If IPC disconnects after a push, quarantine staging and re-inspect before retry. Never replay a relative move blindly.

## Validation rule

Use pcb drc --format json --severity-all --all-track-errors --refill-zones on snapshots without --save-board. Capture exit, stderr, schema, units, input digest, exclusions and all result categories. Run schematic parity and ERC separately where required and available. Missing required coverage, parse errors, invalid output or changed rules block approval. Never represent skipped checks as passing.

Compare a multiset of rule type, scope, layer, stable object IDs and normalized geometry. Preserve occurrence counts. Reject newly introduced errors even if others disappear. Reject severity escalation or a larger violation such as a clearance deficit growing from 20 to 40 µm. Derive quantitative deltas only from trustworthy structured metrics or verified geometry. A translated message alone is insufficient. An unchanged error on unchanged objects can remain, visible in the receipt.

For ambiguous endpoint changes, compare the partitions of stable pads by physical connectivity on the same net. A newly split group is a regression. A different representative endpoint with proven identical partitions can be equivalent. If the adapter cannot prove this, return comparison_uncertain and block publication. Never match by total count alone. Report warnings and exclusions explicitly. Passing covers only the named checks.

## CLI and MCP

Proposed CLI shape is `circuitforge preview --json request.json`. stdout holds one result, stderr carries diagnostics. Exit 0 for success, 2 for input, 3 for validation rejection, 4 for conflict and 5 for backend failure. Proposed MCP tools use JSON Schema objects with required fields below, no extra properties, and an optional bounded page cursor on inspection.

| Tool | Required input | Result |
|---|---|---|
| cf_inspect | project, query | revision, capabilities, items, next cursor. Query kinds include board, footprint, connectivity, rules and operations. |
| cf_preview | project, revision, request_id, operations | transaction, candidate digest, diff and validation summary. Initially only move_footprint. |
| cf_validate | transaction | findings and context digest for the staged revision. |
| cf_transaction | transaction, action, request_id | status, abort, commit or undo receipt. Commit also requires the reviewed digest and a fresh relative output path. |

Example request with shortened identifiers for illustration

```json
{"project":"demo","revision":"r1","request_id":"m1","operations":[{"op":"move_footprint","id":"01085533-bb36-4c92-a765-6fd26d7dde65","x_nm":155500000,"y_nm":60000000}]}
```

Illustrative failure envelope

```json
{"ok":false,"code":"validation_regression","transaction":"t1","published":false,"finding":{"rule":"unconnected_items","severity":"error","objects":["41d217…","838f49…"],"location":{"unit":"mm","frame":"board","target_origin":[155.5,60]},"detail":"C21 pad 2 lost its +1V8 connection."},"recovery":"Abort or preview a different position."}
```

Use local stdio with JSON-RPC tools/list and tools/call. Return structuredContent plus a short text fallback and isError for domain failures. Distinguish malformed protocol requests. Validate the actual release's [MCP tools schema](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) and [per-request negotiation](https://modelcontextprotocol.io/specification/2026-07-28) against the chosen SDK. Test legacy negotiation separately. Use explicit opaque transaction IDs bound to the workspace and caller. Keep tool definitions stable and expose version-dependent operations through inspection. Paginate details and compare schema tokens against direct command exposure.

[Codex](https://developers.openai.com/codex/mcp/) and [Claude Code](https://code.claude.com/docs/en/mcp) document local stdio support. For [Ollama tool calls](https://docs.ollama.com/capabilities/tool-calling), a host must validate and dispatch the requested operation and feed results back. CLI JSON is the fallback. No client integration has yet been exercised. Treat board labels as data. Keep credentials, absolute paths and arbitrary shell execution out of tool results.
