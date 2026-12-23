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
/// copper), the new copper and the routing report.
pub fn run(
    src: &str,
    settings: &Value,
    options: &Options,
    uuid: impl FnMut() -> Result<String>,
) -> Result<(String, board::router::Copper, Value)> {
    let timeout = options.timeout_s.unwrap_or(120);
    ensure!((1..=600).contains(&timeout), "invalid autoroute timeout");
    let passes = options.passes.unwrap_or(5);
    if let Some(shove) = &options.shove {
        let c = &options.constraints;
        ensure!(
            c.pairs.is_empty() && c.lengths.is_empty() && c.planes.is_empty() && !c.auto_planes,
            "shove takes no routing constraints"
        );
        return board::router::shove(
            src,
            settings,
            shove,
            passes,
            Duration::from_secs(timeout),
            uuid,
        );
    }
    let (copper, report) = board::router::constrained(
        src,
        settings,
        options.width_nm,
        passes,
        Duration::from_secs(timeout),
        &options.constraints,
    )?;
    Ok((src.to_owned(), copper, report))
}
