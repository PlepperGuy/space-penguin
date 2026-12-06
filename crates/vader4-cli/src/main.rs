use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use vader4_core::model::{ButtonAction, PhysicalButton, Profile};
use vader4_core::profile::{diff_profiles, load_from_path, save_to_path};
use vader4_core::protocol::codec::{ProfileCodec, Vader4Codec};
use vader4_core::protocol::RawFlashBlob;
use vader4_core::transport::usb::WiredUsbTransport;
use vader4_core::transport::ControllerTransport;
use vader4_core::{Error, Result, Slot};

#[derive(Parser)]
#[command(
    name = "vader4ctl",
    version,
    about = "Configure Flydigi Vader 4 Pro onboard memory over wired USB"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Show connected Vader 4 Pro info and active onboard slot
    Info,

    /// Generate a default TOML or JSON profile file
    InitProfile {
        /// Output path (.toml or .json)
        path: PathBuf,
    },

    /// Validate a profile file against schema and hardware constraints
    Validate {
        /// Profile path (.toml or .json)
        path: PathBuf,
    },

    /// Show field-level differences between two profile files
    Diff {
        file_a: PathBuf,
        file_b: PathBuf,
    },

    /// Read a profile from controller onboard memory
    Dump {
        #[arg(long, value_parser = parse_slot)]
        slot: Slot,
        /// Write decoded profile to TOML/JSON
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Also save raw onboard flash bytes
        #[arg(long)]
        raw: Option<PathBuf>,
    },

    /// Validate, back up, diff, and write a profile to onboard flash
    Apply {
        path: PathBuf,
        #[arg(long, value_parser = parse_slot)]
        slot: Slot,
        /// Validate and preview without writing to flash
        #[arg(long)]
        dry_run: bool,
        /// Directory for pre-write raw flash backup
        #[arg(long, default_value = "backups")]
        backup_dir: PathBuf,
    },

    /// Quick button remap shorthand (e.g. M1=A M2=B C=KEY:F12)
    Map {
        #[arg(long, value_parser = parse_slot)]
        slot: Slot,
        #[arg(required = true)]
        mappings: Vec<String>,
    },

    /// Switch the active onboard profile slot (1-4)
    Slot {
        #[arg(value_parser = parse_slot)]
        slot: Slot,
    },

    /// Back up all 4 onboard flash slots as raw binaries
    Backup {
        dir: PathBuf,
    },

    /// Restore a raw flash binary to an onboard slot
    Restore {
        bin: PathBuf,
        #[arg(long, value_parser = parse_slot)]
        slot: Slot,
    },

    /// Decode a raw backup binary (archive or split config + LED) to TOML/JSON
    DecodeRaw {
        /// Config or combined archive binary (.bin)
        bin: PathBuf,
        /// Optional separate 500-byte NewLedConfig binary
        #[arg(long)]
        led: Option<PathBuf>,
        /// Optional output path (.toml or .json); prints TOML to stdout if omitted
        #[arg(short, long)]
        output: Option<PathBuf>,
    },

    /// Read or update controller-wide hardware settings
    Global {
        #[arg(long, value_name = "HZ")]
        polling_rate: Option<u16>,
        #[arg(long, value_name = "MIN")]
        sleep: Option<u8>,
        #[arg(long, value_name = "BITS")]
        stick_resolution: Option<u8>,
        #[arg(long)]
        anti_jitter: Option<bool>,
        #[arg(long)]
        auto_correct: Option<bool>,
        #[arg(long)]
        rebounce: Option<bool>,
    },

    /// Check GitHub Releases for a newer version of vader4ctl / vader4-gui
    CheckUpdate,

    /// Download and install the latest release from GitHub
    Update {
        /// Reinstall even if already on the latest version
        #[arg(long)]
        force: bool,
    },
}

fn parse_slot(s: &str) -> std::result::Result<Slot, String> {
    let n: u8 = s
        .parse()
        .map_err(|_| format!("invalid slot '{s}'; expected 1..=4"))?;
    Slot::try_from(n)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Commands::Info => {
            let mut transport = WiredUsbTransport::open()?;
            let info = transport.device_info()?;
            println!("Model:    {}", info.model);
            println!("Firmware: {}", info.firmware_version);
            println!("Mode:     {}", info.mode);
            println!("VID:PID:  {:04x}:{:04x}", info.vid, info.pid);
            if let Some(serial) = info.serial {
                println!("Serial:   {serial}");
            }
            println!("Slot:     {}", info.active_slot);
            if let Some(gs) = transport.read_global_settings()? {
                println!(
                    "Global:   {} Hz, {}s sleep ({} min), {}-bit sticks, sens {}, anti-jitter={}, auto-correct={}, round_type={}",
                    gs.polling_rate_hz,
                    gs.sleep_timeout_min as u16 * 60,
                    gs.sleep_timeout_min,
                    gs.stick_resolution_bits,
                    gs.stick_center_sensitivity,
                    gs.trigger_anti_jitter,
                    gs.stick_auto_correct,
                    gs.round_type
                );
            }
            Ok(())
        }
        Commands::InitProfile { path } => {
            let profile = Profile::default();
            save_to_path(&profile, &path)?;
            println!("Wrote default profile to {}", path.display());
            Ok(())
        }
        Commands::Validate { path } => {
            let profile = load_from_path(&path)?;
            println!(
                "OK: '{}' (schema v{}, {} button mapping(s), {} macro(s))",
                profile.name,
                profile.schema_version,
                profile.buttons.mappings.len(),
                profile.macros.definitions.len()
            );
            Ok(())
        }
        Commands::Diff { file_a, file_b } => {
            let a = load_from_path(&file_a)?;
            let b = load_from_path(&file_b)?;
            let diffs = diff_profiles(&a, &b)?;
            if diffs.is_empty() {
                println!("No differences.");
            } else {
                for entry in diffs {
                    println!("{}: {} -> {}", entry.path, entry.before, entry.after);
                }
            }
            Ok(())
        }
        Commands::Dump { slot, output, raw } => {
            let mut transport = WiredUsbTransport::open()?;
            let blob = transport.read_raw_slot(slot)?;
            if let Some(raw_path) = raw {
                let archive = blob.to_archive_bytes();
                fs::write(&raw_path, &archive)?;
                println!("Saved raw {} bytes to {}", archive.len(), raw_path.display());
            }
            let profile = Vader4Codec.decode_profile(&blob)?;
            if let Some(out_path) = output {
                save_to_path(&profile, &out_path)?;
                println!("Saved decoded profile to {}", out_path.display());
            } else {
                println!("{}", vader4_core::profile::to_toml_pretty(&profile)?);
            }
            Ok(())
        }
        Commands::Apply {
            path,
            slot,
            dry_run,
            backup_dir,
        } => {
            let profile = load_from_path(&path)?;
            for note in Vader4Codec::host_emulation_warnings(&profile) {
                eprintln!("note: {note}");
            }
            if dry_run {
                let encoded = Vader4Codec.encode_profile(&profile)?;
                let archive = encoded.to_archive_bytes();
                println!(
                    "Dry-run OK: '{}' validated and encoded ({} config + {} LED = {} archive bytes) for {slot}",
                    profile.name,
                    encoded.bytes.len(),
                    encoded.led_bytes.as_ref().map_or(0, Vec::len),
                    archive.len()
                );
                return Ok(());
            }
            let mut transport = WiredUsbTransport::open()?;
            let existing = transport.read_raw_slot(slot)?;
            fs::create_dir_all(&backup_dir)?;
            let backup_file = backup_dir.join(format!("slot-{}.bin", slot.as_u8()));
            fs::write(&backup_file, existing.to_archive_bytes())?;
            println!("Backed up {slot} to {}", backup_file.display());
            let encoded = Vader4Codec.encode_profile_onto(&profile, Some(&existing))?;
            transport.write_raw_slot(slot, &encoded)?;
            transport.save_flash()?;
            println!("Applied '{}' to {slot}", profile.name);
            Ok(())
        }
        Commands::Map { slot, mappings } => {
            let parsed = parse_quick_mappings(&mappings)?;
            let mut transport = WiredUsbTransport::open()?;
            let raw = transport.read_raw_slot(slot)?;
            let mut profile = Vader4Codec.decode_profile(&raw)?;
            for (physical, action) in parsed {
                if let Some(existing) = profile
                    .buttons
                    .mappings
                    .iter_mut()
                    .find(|m| m.physical == physical)
                {
                    existing.action = action;
                } else {
                    profile.buttons.mappings.push(vader4_core::model::ButtonMapping {
                        physical,
                        action,
                        turbo: None,
                    });
                }
            }
            let encoded = Vader4Codec.encode_profile_onto(&profile, Some(&raw))?;
            transport.write_raw_slot(slot, &encoded)?;
            transport.save_flash()?;
            println!("Updated {} mapping(s) on {slot}", mappings.len());
            Ok(())
        }
        Commands::Slot { slot } => {
            let mut transport = WiredUsbTransport::open()?;
            transport.set_active_slot(slot)?;
            println!("Switched active onboard profile to {slot}");
            Ok(())
        }
        Commands::Backup { dir } => {
            fs::create_dir_all(&dir)?;
            let mut transport = WiredUsbTransport::open()?;
            for idx in 1..=4 {
                let slot = Slot::try_from(idx).map_err(Error::Validation)?;
                let blob = transport.read_raw_slot(slot)?;
                let out = dir.join(format!("slot-{idx}.bin"));
                fs::write(&out, blob.to_archive_bytes())?;
                println!("Backed up {slot} -> {}", out.display());
            }
            Ok(())
        }
        Commands::Restore { bin, slot } => {
            let bytes = fs::read(&bin)?;
            let blob = RawFlashBlob::from_archive_bytes(&bytes)?;
            let mut transport = WiredUsbTransport::open()?;
            transport.write_raw_slot(slot, &blob)?;
            transport.save_flash()?;
            println!("Restored {} to {slot}", bin.display());
            Ok(())
        }
        Commands::DecodeRaw { bin, led, output } => {
            let cfg_bytes = fs::read(&bin)?;
            let blob = if let Some(led_path) = led {
                let led_bytes = fs::read(&led_path)?;
                RawFlashBlob::with_led(cfg_bytes, led_bytes)
            } else {
                RawFlashBlob::from_archive_bytes(&cfg_bytes)?
            };
            let profile = Vader4Codec.decode_profile(&blob)?;
            if let Some(out_path) = output {
                save_to_path(&profile, &out_path)?;
                println!("Saved decoded profile to {}", out_path.display());
            } else {
                println!("{}", vader4_core::profile::to_toml_pretty(&profile)?);
            }
            Ok(())
        }
        Commands::Global {
            polling_rate,
            sleep,
            stick_resolution,
            anti_jitter,
            auto_correct,
            rebounce,
        } => {
            let mut transport = WiredUsbTransport::open()?;
            let mut gs = transport.read_global_settings()?.ok_or_else(|| {
                Error::Transport("controller did not return global settings".into())
            })?;
            let mut changed = false;
            if let Some(hz) = polling_rate {
                if !matches!(hz, 125 | 250 | 500 | 1000) {
                    return Err(Error::Validation(format!(
                        "invalid polling rate {hz}; expected 125, 250, 500, or 1000"
                    )));
                }
                gs.polling_rate_hz = hz;
                changed = true;
            }
            if let Some(min) = sleep {
                if min > 120 {
                    return Err(Error::Validation(format!(
                        "sleep timeout {min} exceeds max 120 minutes"
                    )));
                }
                gs.sleep_timeout_min = min;
                changed = true;
            }
            if let Some(bits) = stick_resolution {
                if !(8..=12).contains(&bits) {
                    return Err(Error::Validation(format!(
                        "stick resolution {bits} must be 8..=12 bits"
                    )));
                }
                gs.stick_resolution_bits = bits;
                changed = true;
            }
            if let Some(v) = anti_jitter {
                gs.trigger_anti_jitter = v;
                changed = true;
            }
            if let Some(v) = auto_correct {
                gs.stick_auto_correct = v;
                changed = true;
            }
            if let Some(v) = rebounce {
                gs.stick_rebounce_algorithm = v;
                changed = true;
            }
            if changed {
                transport.write_global_settings(&gs)?;
                println!("Updated controller global settings:");
            }
            println!(
                "Polling: {} Hz | Sleep: {} min | Stick Res: {}-bit | Sens: {} | Anti-Jitter: {} | Auto-Correct: {} | Rebounce: {} | RoundType: {}",
                gs.polling_rate_hz,
                gs.sleep_timeout_min,
                gs.stick_resolution_bits,
                gs.stick_center_sensitivity,
                gs.trigger_anti_jitter,
                gs.stick_auto_correct,
                gs.stick_rebounce_algorithm,
                gs.round_type
            );
            Ok(())
        }
        Commands::CheckUpdate => {
            let release = vader4_core::update::check_latest_release()?;
            let current = vader4_core::update::CURRENT_VERSION;
            if release.is_newer {
                println!(
                    "Update available: v{} -> {} ({})",
                    current, release.tag_name, release.html_url
                );
                if !release.body.trim().is_empty() {
                    println!("\n{}", release.body.trim());
                }
            } else {
                println!(
                    "vader4ctl is up to date (v{}, latest on GitHub: {})",
                    current, release.tag_name
                );
            }
            Ok(())
        }
        Commands::Update { force } => {
            let release = vader4_core::update::check_latest_release()?;
            let current = vader4_core::update::CURRENT_VERSION;
            if !release.is_newer && !force {
                println!(
                    "Already on latest version (v{}, latest: {}). Pass --force to reinstall.",
                    current, release.tag_name
                );
                return Ok(());
            }
            println!("Downloading {} from {}...", release.tag_name, release.html_url);
            let outcome = vader4_core::update::self_update(&release)?;
            println!("Successfully updated to v{}:", outcome.version);
            for path in outcome.updated_binaries {
                println!("  - {}", path.display());
            }
            Ok(())
        }
    }
}

fn parse_quick_mappings(specs: &[String]) -> Result<Vec<(PhysicalButton, ButtonAction)>> {
    let mut out = Vec::with_capacity(specs.len());
    for spec in specs {
        let (lhs, rhs) = spec.split_once('=').ok_or_else(|| {
            Error::Validation(format!("invalid mapping '{spec}'; expected BUTTON=ACTION"))
        })?;
        let physical = PhysicalButton::from_cli_str(lhs)?;
        let rhs_trim = rhs.trim();
        let action = if rhs_trim.eq_ignore_ascii_case("default") {
            ButtonAction::Default
        } else if rhs_trim.eq_ignore_ascii_case("disabled") || rhs_trim.eq_ignore_ascii_case("none")
        {
            ButtonAction::Disabled
        } else if let Some(key) = rhs_trim.strip_prefix("KEY:").or_else(|| rhs_trim.strip_prefix("key:")) {
            ButtonAction::KeyboardKey {
                key: key.trim().to_string(),
            }
        } else {
            ButtonAction::GamepadButton {
                button: PhysicalButton::from_cli_str(rhs_trim)?,
            }
        };
        out.push((physical, action));
    }
    Ok(out)
}
