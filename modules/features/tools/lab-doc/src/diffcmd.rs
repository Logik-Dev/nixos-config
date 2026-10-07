//! `lab-doc diff <ancien> <nouveau>` — changelog exact entre deux générations,
//! à partir de leurs `facts.json` (cf. item 24 du plan).

use std::error::Error;
use std::fs;
use std::path::Path;

use lab_core::diff;
use lab_core::facts::Facts;

pub fn run(old_path: &Path, new_path: &Path) -> Result<(), Box<dyn Error>> {
    let old = Facts::from_json(&fs::read_to_string(old_path)?)?;
    let new = Facts::from_json(&fs::read_to_string(new_path)?)?;
    let facts_diff = diff::diff(&old, &new);
    if facts_diff.is_empty() {
        println!("aucun changement de config entre les deux faits");
        return Ok(());
    }
    for line in facts_diff.lines() {
        println!("{line}");
    }
    Ok(())
}
