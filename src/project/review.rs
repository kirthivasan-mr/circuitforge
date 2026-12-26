//! Final board review for agents: stated loads, open findings and a bounded
//! number of fix rounds. State lives in the project store, never in a revision.
use super::*;

const MAX_FIXES: usize = 3;
/// A pause this long means a new task, so counting starts again.
const NEW_TASK_MS: u64 = 60 * 60 * 1000;
/// Advisories an agent can act on. The rest are returned as notes, including
/// plane gaps, which two-layer boards cannot avoid.
const FIXABLE: [&str; 7] = [
    "narrow_track",
    "few_vias",
    "hot_part",
    "thermal_vias",
    "over_rating",
    "distant_decoupling",
    "crystal_ground_mismatch",
];

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct State {
    loads: board::Loads,
    /// Revisions reviewed for the current task, oldest first.
    rounds: Vec<String>,
    last_ms: u64,
}
fn now() -> Result<u64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64)
}
/// Count this revision once and return how many fix rounds came before it.
fn count(state: &mut State, revision: &str, now: u64, restart: bool) -> usize {
    if restart || now.saturating_sub(state.last_ms) > NEW_TASK_MS {
        state.rounds.clear();
    }
    if state.rounds.last().is_none_or(|r| r != revision) {
        state.rounds.push(revision.to_owned());
    }
    state.last_ms = now;
    state.rounds.len() - 1
}
/// What the agent does next.
fn verdict(total: usize, done: usize) -> (&'static str, &'static str) {
    if total == 0 {
        (
            "clear",
            "The checks found nothing to fix. Look at the pictures. If they show a real problem, fix it with cf_draft, commit and review again. Otherwise report the result, the loads you used and what is still unknown.",
        )
    } else if done >= MAX_FIXES {
        (
            "stop",
            "Three fix rounds are done. Do not change the board again. Tell the user what is still open and why, and let them decide.",
        )
    } else {
        (
            "fix",
            "Fix the todo items and problems you see in the pictures in one cf_draft, commit it, then run this review again. Leave an item only with a reason you tell the user.",
        )
    }
}
fn place(v: &Value) -> Option<[f64; 2]> {
    let xy = &v["xy_nm"];
    if let (Some(x), Some(y)) = (xy[0].as_f64(), xy[1].as_f64()) {
        return Some([x / 1e6, y / 1e6]);
    }
    let pos = &v["items"][0]["pos"];
    Some([pos["x"].as_f64()?, pos["y"].as_f64()?])
}
/// Split a validation into what to fix and what to know.
fn sort_findings(v: &Value) -> (Vec<Value>, Vec<Value>) {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut todo = vec![];
    if v["unrouted"].as_u64().unwrap_or(0) > 0 {
        todo.push(json!({"kind":"unrouted","count":v["unrouted"],"message":format!("{} connection(s) have no copper.", v["unrouted"])}));
    }
    let errors = list(&v["findings"])
        .into_iter()
        .filter(|f| f["severity"] == "error");
    let mut seen = std::collections::BTreeSet::new();
    for mut f in errors.chain(list(&v["blocking_findings"])) {
        if seen.insert(f.to_string()) {
            f["kind"] = json!("drc");
            todo.push(f);
        }
    }
    let (fix, notes) = list(&v["advisories"])
        .into_iter()
        .partition::<Vec<_>, _>(|a| a["kind"].as_str().is_some_and(|k| FIXABLE.contains(&k)));
    todo.extend(fix);
    todo.extend(list(&v["zones"]["warnings"]));
    // Distant decoupling is already in the advisories.
    todo.extend(
        list(&v["manufacturing_issues"])
            .into_iter()
            .filter(|i| i["kind"] != "distant_decoupling"),
    );
    (todo, notes)
}

impl Project {
    fn review_file(&self) -> PathBuf {
        // Live projects own their store. Exports of one board share a store and state.
        let folder = self.root.file_name().unwrap_or_default().to_string_lossy();
        let owner = if self.is_live() {
            ""
        } else {
            folder.split(".cf-export-").next().unwrap_or_default()
        };
        let key = hash(format!("{owner}\n{}", self.name));
        self.store.join(format!("review-{}.json", &key[..24]))
    }
    fn review_state(&self) -> State {
        fs::read(self.review_file())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn save_review(&self, state: &State) -> Result<()> {
        fs::create_dir_all(&self.store)?;
        crate::active::atomic(&self.review_file(), &serde_json::to_vec(state)?)
    }
    /// Loads stated earlier, so every later check uses them.
    pub(super) fn loads(&self) -> board::Loads {
        self.review_state().loads
    }
    /// Add loads and return all that are known for this project.
    pub(super) fn state_loads(&self, text: &str, new: &board::Loads) -> Result<board::Loads> {
        let mut state = self.review_state();
        if !new.is_empty() || new.temp_rise_c.is_some() {
            state.loads.merge(text, new)?;
            self.save_review(&state)?;
        }
        Ok(state.loads)
    }
    pub fn reviewed(&self, revision: &str) -> bool {
        self.review_state().rounds.iter().any(|r| r == revision)
    }
    /// Check the saved board with the stated loads. Marks in the result are
    /// numbered like the rings `crate::diagram` draws.
    pub fn final_review(&self, revision: &str, new: &board::Loads, restart: bool) -> Result<Value> {
        let mut state = self.review_state();
        let text = fs::read_to_string(self.root.join(&self.name))?;
        state.loads.merge(&text, new)?;
        self.save_review(&state)?;
        let checked = self.baseline(revision)?;
        let v = &checked["validation"];
        let done = count(&mut state, revision, now()?, restart);
        self.save_review(&state)?;

        let (mut todo, notes) = sort_findings(v);
        let total = todo.len();
        todo.truncate(40);
        let mut marks = vec![];
        for item in &mut todo {
            if let Some(at) = place(item).filter(|_| marks.len() < 9) {
                marks.push(at);
                item["mark"] = json!(marks.len());
            }
        }
        let (status, next) = verdict(total, done);
        Ok(json!({
            "revision":revision,"status":status,"fix_rounds_done":done,"max_fix_rounds":MAX_FIXES,
            "todo":todo,"todo_total":total,"notes":notes,"unrouted":v["unrouted"],
            "loads":v["loads"],"marks_mm":marks,"next":next,
            "look_for":["power tracks that get thin or squeeze through a gap","long detours, sharp corners and tracks crowding pads","single vias on power or ground paths","small or cut-up copper around parts that get warm","ground areas joined only by a thin strip"],
            "note":quality::NOTICE
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounds_count_changed_boards_and_restart() {
        let mut s = State::default();
        assert_eq!(count(&mut s, "a", 10_000_000, false), 0);
        // Reviewing the same board again, for example with new loads, is free.
        assert_eq!(count(&mut s, "a", 10_000_001, false), 0);
        assert_eq!(count(&mut s, "b", 10_000_002, false), 1);
        assert_eq!(count(&mut s, "c", 10_000_003, false), 2);
        assert_eq!(count(&mut s, "d", 10_000_004, false), MAX_FIXES);
        assert_eq!(count(&mut s, "e", 10_000_005, true), 0);
        assert_eq!(count(&mut s, "f", 10_000_006, false), 1);
        assert_eq!(count(&mut s, "g", 10_000_007 + NEW_TASK_MS, false), 0);
        assert_eq!(verdict(2, 0).0, "fix");
        assert_eq!(verdict(2, MAX_FIXES - 1).0, "fix");
        assert_eq!(verdict(2, MAX_FIXES).0, "stop");
        assert_eq!(verdict(0, MAX_FIXES).0, "clear");
    }
    #[test]
    fn splits_work_from_notes() {
        let drc = json!({"type":"clearance","severity":"error","items":[{"pos":{"x":4,"y":7}}]});
        let near = json!({"kind":"distant_decoupling","xy_nm":[1000000,2000000]});
        let v = json!({"unrouted":2,"findings":[drc,{"type":"silk","severity":"warning"}],"blocking_findings":[drc],
            "advisories":[{"kind":"power_without_source"},near],"manufacturing_issues":[near,{"kind":"oversized_outline"}],
            "zones":{"warnings":[{"kind":"empty_fill"}]}});
        let (todo, notes) = sort_findings(&v);
        let kinds: Vec<_> = todo.iter().map(|t| t["kind"].as_str().unwrap()).collect();
        assert_eq!(
            kinds,
            [
                "unrouted",
                "drc",
                "distant_decoupling",
                "empty_fill",
                "oversized_outline"
            ]
        );
        assert_eq!(notes.len(), 1);
        assert_eq!(place(&todo[1]), Some([4., 7.]));
        assert_eq!(place(&todo[2]), Some([1., 2.]));
        assert_eq!(place(&todo[0]), None);
    }
}
