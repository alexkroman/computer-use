//! Click accuracy on single screenshots.
//!
//! Each item is a screenshot, an instruction and the region a correct click
//! lands in, taken from public grounding benchmarks (OSWorld-G, ScreenSpot-v2,
//! ScreenSpot-Pro; see `evals/reference`). The screenshot goes
//! through the agent's own prompt and image scaling, so the number says how
//! well *this agent* clicks, not how well the bare model does.

use crate::action::Action;
use crate::agent::first_action;
use crate::llm::Llm;
use anyhow::{Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
pub struct Item {
    pub id: String,
    pub source: String,
    #[serde(default)]
    pub group: String,
    pub image: String,
    pub instruction: String,
    /// "box", "polygon", or "refusal" (the target is not on the screen).
    pub kind: String,
    #[serde(default, rename = "box")]
    pub bbox: Option<[f64; 4]>,
    #[serde(default)]
    pub polygon: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Scored {
    pub id: String,
    pub source: String,
    pub group: String,
    pub correct: bool,
    /// The click in image pixels, when the model clicked.
    pub click: Option<(f64, f64)>,
    pub said: String,
}

pub fn load(manifest: &Path) -> Result<Vec<Item>> {
    let text = std::fs::read_to_string(manifest).with_context(|| format!("reading {}", manifest.display()))?;
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).with_context(|| format!("bad item: {line}")))
        .collect()
}

/// Even-odd ray casting over a flat `[x, y, x, y, ...]` outline.
pub fn in_polygon(outline: &[f64], x: f64, y: f64) -> bool {
    let points: Vec<(f64, f64)> = outline.as_chunks::<2>().0.iter().map(|p| (p[0], p[1])).collect();
    let mut inside = false;
    let mut j = points.len().wrapping_sub(1);
    for i in 0..points.len() {
        let (xi, yi) = points[i];
        let (xj, yj) = points[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Whether the model's first action answers the item, as the source
/// benchmarks score it: a click inside the region, or declining a target
/// that is not there.
pub fn judge(item: &Item, action: &Result<Action, String>, size: (u32, u32)) -> (bool, Option<(f64, f64)>) {
    let click = match action {
        Ok(Action::Click { at, .. }) | Ok(Action::MouseMove { at }) => Some((at.0 / 1000.0 * size.0 as f64, at.1 / 1000.0 * size.1 as f64)),
        _ => None,
    };
    let correct = match (item.kind.as_str(), click) {
        ("refusal", _) => matches!(action, Ok(Action::Terminate { success: false, .. })),
        ("box", Some((x, y))) => item.bbox.is_some_and(|b| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3]),
        ("polygon", Some((x, y))) => item.polygon.as_ref().is_some_and(|p| in_polygon(p, x, y)),
        _ => false,
    };
    (correct, click)
}

async fn score_one(llm: &Llm, root: &Path, item: Item, platform: &str, edge: u32) -> Scored {
    let mut scored = Scored {
        id: item.id.clone(),
        source: item.source.clone(),
        group: item.group.clone(),
        correct: false,
        click: None,
        said: String::new(),
    };
    let path = root.join(&item.image);
    let shot = match image::open(&path) {
        Ok(image) => image.to_rgb8(),
        Err(e) => {
            scored.said = format!("cannot read {}: {e}", path.display());
            return scored;
        }
    };
    // The benchmarks ask where to click, so the task says so: left to
    // itself the agent sometimes answers with a shortcut or a scroll, which
    // is a fair move in a live task but says nothing about its aim.
    let task = format!(
        "Point at one place on this screen. Reply with a single left_click on the element or position that this \
instruction refers to, without doing anything else first: \"{}\". If what it refers to is not on this screen, \
call terminate with status \"failure\" instead.",
        item.instruction
    );
    match first_action(llm, &shot, platform, &task, edge).await {
        Ok(decision) => {
            let (correct, click) = judge(&item, &decision.action, shot.dimensions());
            scored.correct = correct;
            scored.click = click;
            // With no call to show, what it wrote instead says why.
            scored.said =
                if decision.call_json.is_null() { format!("no call: {}", decision.thought) } else { decision.call_json.to_string() };
        }
        Err(e) => scored.said = format!("error: {e:#}"),
    }
    scored
}

pub struct Options {
    pub jobs: usize,
    pub limit: Option<usize>,
    pub platform: String,
    pub image_edge: u32,
    pub out: Option<PathBuf>,
}

/// Runs every item of `manifest` and prints accuracy by source and group.
pub async fn run(llm: &Llm, manifest: &Path, options: &Options) -> Result<f64> {
    let mut items = load(manifest)?;
    if let Some(limit) = options.limit {
        items.truncate(limit);
    }
    let root = manifest.parent().unwrap_or(Path::new(".")).join("data");
    let total = items.len();
    let mut results: Vec<Scored> = Vec::with_capacity(total);
    let mut stream = futures_util::stream::iter(items)
        .map(|item| score_one(llm, &root, item, &options.platform, options.image_edge))
        .buffer_unordered(options.jobs.max(1));
    while let Some(scored) = stream.next().await {
        results.push(scored);
        if results.len().is_multiple_of(25) {
            let right = results.iter().filter(|r| r.correct).count();
            eprintln!("  {}/{total}  {:.1}%", results.len(), 100.0 * right as f64 / results.len() as f64);
        }
    }
    drop(stream);
    results.sort_by(|a, b| a.id.cmp(&b.id));

    let mut by_source: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut by_group: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();
    for r in &results {
        for tally in [by_source.entry(r.source.clone()).or_default(), by_group.entry((r.source.clone(), r.group.clone())).or_default()] {
            tally.0 += r.correct as usize;
            tally.1 += 1;
        }
    }
    println!("| Set | Group | Correct | Items | Accuracy |");
    println!("| --- | --- | ---: | ---: | ---: |");
    for ((source, group), (right, n)) in &by_group {
        println!("| {source} | {group} | {right} | {n} | {:.1}% |", 100.0 * *right as f64 / *n as f64);
    }
    for (source, (right, n)) in &by_source {
        println!("| **{source}** | all | {right} | {n} | {:.1}% |", 100.0 * *right as f64 / *n as f64);
    }
    let right = results.iter().filter(|r| r.correct).count();
    let accuracy = if total == 0 { 0.0 } else { right as f64 / total as f64 };
    println!("| **All** | | {right} | {total} | {:.1}% |", 100.0 * accuracy);
    if let Some(out) = &options.out {
        if let Some(dir) = out.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(out, serde_json::to_string_pretty(&results)?)?;
    }
    Ok(accuracy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computer::Button;

    fn item(kind: &str) -> Item {
        Item {
            id: "t".into(),
            source: "s".into(),
            group: String::new(),
            image: String::new(),
            instruction: String::new(),
            kind: kind.into(),
            bbox: Some([100.0, 100.0, 200.0, 150.0]),
            polygon: Some(vec![0.0, 0.0, 100.0, 0.0, 0.0, 100.0]),
        }
    }

    fn click(x: f64, y: f64) -> Result<Action, String> {
        Ok(Action::Click { at: (x, y), button: Button::Left, count: 1, modifiers: vec![] })
    }

    #[test]
    fn a_click_is_scaled_from_the_grid_to_the_image() {
        // 1000x500 image: grid (150, 250) is pixel (150, 125).
        assert_eq!(judge(&item("box"), &click(150.0, 250.0), (1000, 500)), (true, Some((150.0, 125.0))));
        assert!(!judge(&item("box"), &click(150.0, 350.0), (1000, 500)).0);
    }

    #[test]
    fn a_polygon_counts_only_its_inside() {
        assert!(judge(&item("polygon"), &click(20.0, 20.0), (1000, 1000)).0);
        assert!(!judge(&item("polygon"), &click(80.0, 80.0), (1000, 1000)).0);
    }

    #[test]
    fn a_missing_target_must_be_declined() {
        let declined = Ok(Action::Terminate { success: false, answer: None });
        assert!(judge(&item("refusal"), &declined, (1000, 1000)).0);
        assert!(!judge(&item("refusal"), &click(150.0, 120.0), (1000, 1000)).0);
        assert!(!judge(&item("box"), &declined, (1000, 1000)).0);
    }
}
