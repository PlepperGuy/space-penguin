use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::model::Profile;
use crate::{Error, Result};

/// A single changed field between two profiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileDiffEntry {
    pub path: String,
    pub before: String,
    pub after: String,
}

/// Parses a profile from TOML text and validates it.
pub fn from_toml(input: &str) -> Result<Profile> {
    let profile: Profile = toml::from_str(input).map_err(|e| Error::Toml(e.to_string()))?;
    profile.validate()?;
    Ok(profile)
}

/// Serializes a profile as formatted TOML after validating it.
pub fn to_toml_pretty(profile: &Profile) -> Result<String> {
    profile.validate()?;
    toml::to_string_pretty(profile).map_err(|e| Error::Toml(e.to_string()))
}

/// Parses a profile from JSON text and validates it.
pub fn from_json(input: &str) -> Result<Profile> {
    let profile: Profile = serde_json::from_str(input)?;
    profile.validate()?;
    Ok(profile)
}

/// Serializes a profile as formatted JSON after validating it.
pub fn to_json_pretty(profile: &Profile) -> Result<String> {
    profile.validate()?;
    Ok(serde_json::to_string_pretty(profile)?)
}

/// Loads a TOML or JSON profile from disk (detected by `.json` extension, defaulting to TOML).
pub fn load_from_path(path: &Path) -> Result<Profile> {
    let raw = fs::read_to_string(path)?;
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("json") => from_json(&raw),
        _ => from_toml(&raw),
    }
}

/// Saves a validated profile to disk as TOML or JSON (detected by `.json` extension).
pub fn save_to_path(profile: &Profile, path: &Path) -> Result<()> {
    let content = match path.extension().and_then(|e| e.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("json") => to_json_pretty(profile)?,
        _ => to_toml_pretty(profile)?,
    };
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, content)?;
    Ok(())
}

/// Computes a structured field-level diff between two profiles.
pub fn diff_profiles(a: &Profile, b: &Profile) -> Result<Vec<ProfileDiffEntry>> {
    let va = serde_json::to_value(a)?;
    let vb = serde_json::to_value(b)?;
    let mut diffs = Vec::new();
    collect_value_diffs("", &va, &vb, &mut diffs);
    Ok(diffs)
}

fn collect_value_diffs(
    prefix: &str,
    a: &Value,
    b: &Value,
    out: &mut Vec<ProfileDiffEntry>,
) {
    if a == b {
        return;
    }
    match (a, b) {
        (Value::Object(ma), Value::Object(mb)) => {
            let mut keys: Vec<&String> = ma.keys().chain(mb.keys()).collect();
            keys.sort();
            keys.dedup();
            for key in keys {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                match (ma.get(key), mb.get(key)) {
                    (Some(va), Some(vb)) => collect_value_diffs(&path, va, vb, out),
                    (Some(va), None) => out.push(ProfileDiffEntry {
                        path,
                        before: va.to_string(),
                        after: "<removed>".into(),
                    }),
                    (None, Some(vb)) => out.push(ProfileDiffEntry {
                        path,
                        before: "<added>".into(),
                        after: vb.to_string(),
                    }),
                    (None, None) => {}
                }
            }
        }
        _ => out.push(ProfileDiffEntry {
            path: if prefix.is_empty() {
                "<root>".into()
            } else {
                prefix.to_string()
            },
            before: a.to_string(),
            after: b.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profile_roundtrip_toml_and_json() {
        let profile = Profile::default();
        profile.validate().expect("default profile should validate");

        let toml_text = to_toml_pretty(&profile).expect("serialize toml");
        let parsed_toml = from_toml(&toml_text).expect("parse toml");
        assert_eq!(profile, parsed_toml);

        let json_text = to_json_pretty(&profile).expect("serialize json");
        let parsed_json = from_json(&json_text).expect("parse json");
        assert_eq!(profile, parsed_json);
    }

    #[test]
    fn example_default_profile_parses_and_validates() {
        let raw = include_str!("../../../examples/default-profile.toml");
        let profile = from_toml(raw).expect("example profile should parse and validate");
        assert_eq!(profile.name, "Default Competitive");
        assert_eq!(profile.buttons.mappings.len(), 6);
        assert_eq!(profile.macros.definitions.len(), 1);
    }

    #[test]
    fn diff_detects_changed_fields() {
        let a = Profile::default();
        let mut b = a.clone();
        b.basic.polling_rate_hz = 500;
        b.lighting.brightness = 90;
        let diffs = diff_profiles(&a, &b).expect("diff");
        assert_eq!(diffs.len(), 2);
        assert!(diffs.iter().any(|d| d.path == "basic.polling_rate_hz"));
        assert!(diffs.iter().any(|d| d.path == "lighting.brightness"));
    }
}
