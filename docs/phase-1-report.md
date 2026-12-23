# Phase 1 engineering report

The original proposal, kept for its reasoning. The app has moved on since.

15 December 2026 · Windows x64

**Build a Rust transaction and inspection layer over a separately installed KiCad first.** Use a disposable project in a running PCB editor for writes and run KiCad CLI on disk snapshots for validation. Keep editable source files under human control. Choose 10.0.8 as the first tested target. No other release has passed these experiments.

We used a real example to ask whether moving C21 by 5 mm should succeed. It should be **rejected**. The demo already had 21 error-level findings in this environment. The move produced 25, including a broken +1V8 connection. KiCad's CLI returned zero on both. The original board stayed unchanged. [Experiment record and reproduction](../experiments/README.md) · [Machine-readable results](../experiments/results.json)

| Decision | Recommendation and reason |
|---|---|
| Reuse | Use KiCad's object handling, board serializer, zone refill and rule engines. Use its editor for review. Study Sculta's compact tools and LibrePCB's recovery model. |
| Build independently | Own stable object selection, typed operations, revisions, preview, validation comparison, history, recovery and agent-facing diagnostics. Those decisions have to be consistent across clients. |
| Integrate | Test a replaceable local adapter using the official Python bindings now. Keep CLI validation separate. Evaluate native Rust IPC after protocol licensing and parity checks. |
| Hardest problems | Distinguish equivalent connectivity findings from new faults, preserve project dependencies across format upgrades, and prevent conflicts with unsaved human edits. |
| Postpone | Defer arbitrary file writes, automatic rerouting, schematic mutation, independent ERC/DRC, desktop development, 3D and fabrication claims. |
| First prototype | A real agent identifies one unlocked footprint on an isolated, compatible board, previews an absolute move, validates and exports a reviewable project copy. Demonstrate a successful edit and a rejected routed move. |

## Read in order

1. [Source comparison and licensing](research.md) explains which options survive the evidence.
2. [Experiments](../experiments/README.md) records observed behavior and gaps.
3. [Architecture and interface specification](architecture.md) defines the proposed core and client contracts.
4. [Roadmap and verification](roadmap.md) orders the work and defines exit checks.

**Historical Phase 1 status.** The Phase 1 research handoff is ready for review. The evidence supports a narrow KiCad integration. Distribution terms for bindings, a complete project round trip, live concurrent edits and a reliable comparison for ambiguous violations remain open before relying on this design in production. No product implementation or Phase 2 agent demonstration is claimed.
