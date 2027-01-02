use super::*;
use std::collections::BTreeMap;
fn num(s: &str) -> f64 {
    s.parse::<f64>().unwrap_or_default()
}
fn pair(n: &Node) -> [f64; 2] {
    [num(n.arg(1)), num(n.arg(2))]
}
fn xy(n: &Node, k: &str) -> Option<[f64; 2]> {
    n.all(k).next().map(pair)
}
fn graphic(n: &Node) -> Option<Value> {
    let kind = n
        .tag()
        .strip_prefix("gr_")
        .or_else(|| n.tag().strip_prefix("fp_"))
        .unwrap_or(n.tag());
    let pts = match kind {
        "line" | "segment" | "rect" => vec![xy(n, "start")?, xy(n, "end")?],
        "circle" => vec![xy(n, "center")?, xy(n, "end")?],
        "arc" => vec![xy(n, "start")?, xy(n, "mid")?, xy(n, "end")?],
        "poly" | "polygon" | "filled_polygon" => n.all("pts").next()?.all("xy").map(pair).collect(),
        _ => return None,
    };
    let w = n
        .all("stroke")
        .next()
        .map_or(n.field("width"), |s| s.field("width"));
    Some(
        json!({"kind":kind,"layer":n.field("layer"),"points":pts,"width":num(w),"solid":n.field("fill")=="solid"}),
    )
}
fn via_layers<'a>(v: &Node<'a>) -> Vec<&'a str> {
    v.all("layers")
        .flat_map(|l| (1..l.kids.len()).map(move |i| l.arg(i)))
        .collect()
}
pub fn scene(s: &str) -> Result<Value> {
    let n = root(s)?;
    let nets: BTreeMap<_, _> = n
        .all("net")
        .map(|v| (v.arg(1), v.arg(v.kids.len() - 1)))
        .collect();
    let net = |v: &Node| {
        let id = v.field("net");
        nets.get(id).copied().unwrap_or(id).to_string()
    };
    let fixed = super::copper::fixed_ids(&n);
    let fixed = |v: &Node| v.field("uuid").is_empty() || fixed.contains(v.field("uuid"));
    let mut tracks = vec![];
    let mut vias = vec![];
    let mut art = vec![];
    let mut zones = vec![];
    let mut outlines = vec![];
    let mut parts = BTreeMap::new();
    for v in &n.kids {
        match v.tag(){
 "footprint"=>{
 let pads=v.all("pad").map(|p|{
 let at=p.all("at").next();
 json!({"xy":at.map(pair),"angle":at.map(|a|num(a.arg(3))),"shape":p.arg(3),"size":xy(p,"size"),"drill":num(p.field("drill")),"through":p.arg(2).contains("thru"),"net":net(p),"number":p.arg(1),"id":p.field("uuid")})
 }).collect::<Vec<_>>();
 let value=v.all("property").find(|p|p.arg(1)=="Value").map(|p|p.arg(2));
 let graphics=v.kids.iter().filter_map(graphic).collect::<Vec<_>>();
 parts.insert(v.field("uuid"),json!({"value":value,"pads":pads,"graphics":graphics}));
 },
 "arc"|"segment"=>{if let Some(mut line)=graphic(v){line["net"]=json!(net(v));line["id"]=json!(v.field("uuid"));line["locked"]=json!(fixed(v));tracks.push(line)}},
 "via"=>vias.push(json!({"layers":via_layers(v),"xy":xy(v,"at"),"size":num(v.field("size")),"drill":num(v.field("drill")),"net":net(v),"id":v.field("uuid"),"locked":fixed(v)})),
 "zone"=>{
 let name=if v.field("net_name").is_empty(){net(v)}else{v.field("net_name").to_string()};
 for f in v.all("filled_polygon"){if let Some(mut g)=graphic(f){g["net"]=json!(name);g["island"]=json!(f.all("island").any(|k|k.arg(1)!="no"));zones.push(g)}}
 let layers:Vec<_>=v.all("layer").chain(v.all("layers")).flat_map(|l|(1..l.kids.len()).map(move|i|l.arg(i))).collect();
 let held=if fixed(v){Err("This pour is locked or grouped. Change it in KiCad.".to_owned())}else{zone::settings(&n,v).map_err(|e|e.to_string())};
 for p in v.all("polygon"){if let Some(mut g)=graphic(p){g["kind"]=json!("poly");g["layers"]=json!(layers);g["layer"]=json!(layers.first().copied().unwrap_or(""));g["net"]=json!(name);g["id"]=json!(v.field("uuid"));g["filled"]=json!(v.all("filled_polygon").next().is_some());match &held{Ok(s)=>g["settings"]=json!(s),Err(e)=>g["held"]=json!(e)};outlines.push(g)}}
 },
 _=>if let Some(g)=graphic(v){art.push(g)}
 }
    }
    Ok(
        json!({"parts":parts,"tracks":tracks,"vias":vias,"art":art,"zones":zones,"zone_outlines":outlines}),
    )
}
/// Compact routing view: footprints with absolute pad centres in nm, plus copper.
pub fn pads(s: &str) -> Result<Value> {
    let n = root(s)?;
    let nets: BTreeMap<_, _> = n
        .all("net")
        .map(|v| (v.arg(1), v.arg(v.kids.len() - 1)))
        .collect();
    let net = |id: &str| nets.get(id).copied().unwrap_or(id).to_string();
    let mut parts = vec![];
    for f in n.all("footprint") {
        let at = f.all("at").next().context("missing pose")?;
        let [x, y] = pos(at)?;
        let a = -num(at.arg(3)).to_radians();
        let reference = f
            .all("property")
            .find(|p| p.arg(1) == "Reference")
            .map(|p| p.arg(2));
        let pads = f
            .all("pad")
            .map(|p| {
                let [dx, dy] = p.all("at").next().map(pair).unwrap_or_default();
                let xy = [
                    x + ((dx * a.cos() - dy * a.sin()) * 1e6).round() as i64,
                    y + ((dx * a.sin() + dy * a.cos()) * 1e6).round() as i64,
                ];
                json!({"number":p.arg(1),"net":p.all("net").next().map(|_|zone::net_name(&n,p)),"xy_nm":xy,"through":p.arg(2).contains("thru"),"size":xy_mm(p,"size")})
            })
            .collect::<Vec<_>>();
        parts.push(json!({"ref":reference,"library":f.arg(1),"id":f.field("uuid"),"layer":f.field("layer"),"xy_nm":[x,y],"angle_deg":num(at.arg(3)),"pads":pads}));
    }
    let copper = |v: &Node| json!({"id":v.field("uuid"),"kind":v.tag(),"net":net(v.field("net")),"layer":v.field("layer"),"start":xy_mm(v,"start"),"end":xy_mm(v,"end"),"at":xy_mm(v,"at"),"width":num(v.field("width"))});
    Ok(json!({
        "footprints":parts,
        "tracks":n.all("segment").chain(n.all("arc")).map(copper).collect::<Vec<_>>(),
        "vias":n.all("via").map(|v| {
            let mut data = copper(v);
            data["layers"]=json!(via_layers(v));
            data["drill"]=json!(num(v.field("drill")));
            data["size_mm"]=json!(num(v.field("size")));
            data
        }).collect::<Vec<_>>(),
    }))
}
fn xy_mm(n: &Node, k: &str) -> Option<[f64; 2]> {
    xy(n, k)
}
