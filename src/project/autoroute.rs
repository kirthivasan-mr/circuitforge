use super::*;

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Options {
    #[serde(default)]
    pub constraints: board::router::Constraints,
    pub timeout_s: Option<u64>,
    pub passes: Option<u32>,
    pub width_nm: Option<i64>,
    pub copper_layers: Option<usize>,
    /// Interactive shove: commit this track and reroute what it displaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shove: Option<board::router::Shove>,
}
/// Returns the board text routing applies to (a shove rips and inserts
/// copper, a second run may take up saved tracks), the new copper and the routing report.
pub fn run(
    src: &str,
    settings: &Value,
    options: &Options,
    uuid: impl FnMut() -> Result<String>,
) -> Result<(String, board::router::Copper, Value)> {
    let timeout = options.timeout_s.unwrap_or(120);
    ensure!((1..=600).contains(&timeout), "invalid autoroute timeout");
    let limit = Duration::from_secs(timeout);
    let _watch = board::router::Watch::start(limit);
    let result = search(src, settings, options, limit, uuid);
    // A stopped search still returns what it had.
    ensure!(!board::router::stopped(), CANCELLED);
    result.map_err(|e| match e.to_string().as_str() {
        "no nets to route" => anyhow::anyhow!("Every connection of this board is already routed."),
        "no routes found" => anyhow::anyhow!(
            "no routes found: the autorouter could not make any of the open connections. Make room around their pads, or use more copper layers"
        ),
        _ => e,
    })
}
fn search(
    src: &str,
    settings: &Value,
    options: &Options,
    limit: Duration,
    uuid: impl FnMut() -> Result<String>,
) -> Result<(String, board::router::Copper, Value)> {
    let passes = options.passes.unwrap_or(5);
    if let Some(shove) = &options.shove {
        let c = &options.constraints;
        ensure!(
            c.pairs.is_empty() && c.lengths.is_empty() && c.planes.is_empty() && !c.auto_planes,
            "shove takes no routing constraints"
        );
        return board::router::shove(src, settings, shove, passes, limit, uuid);
    }
    board::router::reroute(
        src,
        settings,
        options.width_nm,
        passes,
        limit,
        &options.constraints,
    )
}
