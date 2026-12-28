use super::{
    CHUNK_DATA_LEN, DINPUT_REPORT_ID, DINPUT_RESP_REPORT_ID, RESPONSE_LEN, SPECIFY_CONFIG_ID,
    XINPUT_CMD_LEN, XINPUT_PREFIX,
};
use crate::{Error, Result};

/// Computes the 8-bit additive checksum (`sum(bytes) & 0xFF`) used by Flydigi frames.
pub fn additive_checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b))
}

/// Defense-in-depth firewall rejecting firmware-upgrade, OTA, bootloader, or factory opcodes.
///
/// See `docs/PROTOCOL.md` Section 3.4 for the complete blocked opcode table.
pub fn validate_safe_command(packet: &[u8]) -> Result<()> {
    if packet.is_empty() {
        return Err(Error::Protocol("cannot transmit empty command packet".into()));
    }

    match packet[0] {
        XINPUT_PREFIX => {
            if packet.len() >= 3 {
                let sub = packet[1];
                let arg = packet[2];
                let blocked = matches!(
                    (sub, arg),
                    (48, 11) | (48, 12) | (48, 15) | (64, 1) | (80, 15)
                );
                if blocked {
                    return Err(Error::Protocol(format!(
                        "blocked dangerous XInput opcode (sub={sub}, arg={arg})"
                    )));
                }
            }
            Ok(())
        }
        DINPUT_REPORT_ID => {
            if packet.len() >= 2 {
                let cmd = packet[1];
                if matches!(cmd, 244..=246) {
                    return Err(Error::Protocol(format!(
                        "blocked dangerous DInput opcode (cmd={cmd})"
                    )));
                }
            }
            Ok(())
        }
        other => Err(Error::Protocol(format!(
            "unrecognized command report prefix 0x{other:02X}"
        ))),
    }
}

/// Wired XInput (`0xA5`) 15-byte command builders and 32-byte response parsers.
pub mod xinput {
    use super::*;

    /// Decoded 32-byte wired XInput vendor response packet.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum XInputResponse {
        GamePadInfo {
            device_id: u8,
            mac: [u8; 4],
            fw_major: u8,
            fw_minor: u8,
            battery: u8,
            cpu_type: u8,
            wired: bool,
            motion_sensor: u8,
            active_slot_idx: u8,
        },
        CurConfigId {
            slot_idx: u8,
        },
        ConfigChunk {
            pkg_idx: u8,
            data: [u8; CHUNK_DATA_LEN],
        },
        LedChunk {
            pkg_idx: u8,
            data: [u8; CHUNK_DATA_LEN],
        },
        StartWriteConfigAck,
        WriteConfigChunkAck {
            pkg_idx: u8,
        },
        StartWriteLedAck,
        WriteLedChunkAck {
            pkg_idx: u8,
        },
        FuncSettings {
            raw: [u8; 10],
        },
        /// Apex 4 `A5 30 04` reply: sleep timeout `[17]`, quick-switch `[18] == 1`.
        SleepSettings {
            sleep_timeout_min: u8,
            quick_switch_config: bool,
        },
        /// Apex 4 `A5 30 02` reply: status bar always-on when `[17] == 0`.
        ScreenSettings {
            status_bar_always_on: bool,
        },
        ReadRandomAck {
            rand_id: u16,
            slot_idx: u8,
        },
        SaveFlashAck {
            ok: bool,
        },
        /// `status` is the raw result byte (`[17]`): Vader 4 Pro answers `0` on success,
        /// Apex 4 answers `1`.
        SwitchConfigAck {
            status: u8,
        },
    }

    /// Builds a 15-byte XInput vendor command with trailing additive checksum.
    pub fn build_cmd(sub_cmd: u8, args: &[u8]) -> [u8; XINPUT_CMD_LEN] {
        let mut buf = [0u8; XINPUT_CMD_LEN];
        buf[0] = XINPUT_PREFIX;
        buf[1] = sub_cmd;
        let copy_len = args.len().min(XINPUT_CMD_LEN - 3);
        buf[2..2 + copy_len].copy_from_slice(&args[..copy_len]);
        buf[XINPUT_CMD_LEN - 1] = additive_checksum(&buf[..XINPUT_CMD_LEN - 1]);
        buf
    }

    pub fn cmd_gamepad_info() -> [u8; XINPUT_CMD_LEN] {
        build_cmd(16, &[])
    }

    pub fn cmd_get_cur_config_id() -> [u8; XINPUT_CMD_LEN] {
        build_cmd(32, &[])
    }

    pub fn cmd_read_config(slot_idx: u8) -> [u8; XINPUT_CMD_LEN] {
        build_cmd(33, &[slot_idx])
    }

    pub fn cmd_read_led(slot_idx: u8) -> [u8; XINPUT_CMD_LEN] {
        build_cmd(38, &[slot_idx])
    }

    pub fn cmd_get_func_config() -> [u8; XINPUT_CMD_LEN] {
        build_cmd(80, &[7])
    }

    pub fn cmd_read_all_config_random_ids() -> [u8; XINPUT_CMD_LEN] {
        build_cmd(80, &[4])
    }

    pub fn cmd_read_random_info(slot_idx: u8) -> [u8; XINPUT_CMD_LEN] {
        build_cmd(80, &[2, slot_idx])
    }

    pub fn cmd_start_write_config(chunk_count: u8, slot_idx: u8) -> [u8; XINPUT_CMD_LEN] {
        build_cmd(37, &[chunk_count, SPECIFY_CONFIG_ID, slot_idx])
    }

    pub fn cmd_write_config_chunk(
        pkg_idx: u8,
        chunk: &[u8; CHUNK_DATA_LEN],
    ) -> [u8; XINPUT_CMD_LEN] {
        let mut buf = [0u8; XINPUT_CMD_LEN];
        buf[0] = XINPUT_PREFIX;
        buf[1] = 36;
        buf[2..12].copy_from_slice(chunk);
        buf[12] = SPECIFY_CONFIG_ID;
        buf[13] = pkg_idx;
        buf[14] = additive_checksum(&buf[..14]);
        buf
    }

    pub fn cmd_start_write_led(slot_idx: u8, chunk_count: u8) -> [u8; XINPUT_CMD_LEN] {
        build_cmd(42, &[slot_idx, chunk_count])
    }

    pub fn cmd_write_led_chunk(
        pkg_idx: u8,
        chunk: &[u8; CHUNK_DATA_LEN],
    ) -> [u8; XINPUT_CMD_LEN] {
        let mut buf = [0u8; XINPUT_CMD_LEN];
        buf[0] = XINPUT_PREFIX;
        buf[1] = 41;
        buf[2..12].copy_from_slice(chunk);
        buf[12] = SPECIFY_CONFIG_ID;
        buf[13] = pkg_idx;
        buf[14] = additive_checksum(&buf[..14]);
        buf
    }

    pub fn cmd_switch_config(slot_idx: u8) -> [u8; XINPUT_CMD_LEN] {
        build_cmd(80, &[5, slot_idx])
    }

    pub fn cmd_save_flash_config(rand_id: u16) -> [u8; XINPUT_CMD_LEN] {
        build_cmd(80, &[3, (rand_id >> 8) as u8, (rand_id & 0xFF) as u8])
    }

    pub fn cmd_set_func_config(sub_cmd: u8, value: u8) -> [u8; XINPUT_CMD_LEN] {
        build_cmd(80, &[sub_cmd, value])
    }

    pub fn cmd_set_sleep_time(minutes: u8) -> [u8; XINPUT_CMD_LEN] {
        build_cmd(48, &[5, minutes])
    }

    /// Apex 4: live force-trigger effect (`ForceTriggerControllerCommandXInput`):
    /// `A5 30 06 <apply> <side> <mode> <params...>`; `apply = 0` is Space Station's preview.
    pub fn cmd_force_trigger(
        side: crate::model::TriggerSide,
        effect: &crate::model::LiveTriggerEffect,
        apply: bool,
    ) -> [u8; XINPUT_CMD_LEN] {
        let mut args = vec![6, u8::from(apply)];
        args.extend(effect.params(side));
        build_cmd(48, &args)
    }

    /// Apex 4: read sleep timeout + quick-switch (`ReadAutoSleepPeriodCommandXInput`).
    pub fn cmd_read_sleep_settings() -> [u8; XINPUT_CMD_LEN] {
        build_cmd(48, &[4])
    }

    /// Apex 4: read screen settings (`ReadScreenSettingCommandXInput`).
    pub fn cmd_read_screen_settings() -> [u8; XINPUT_CMD_LEN] {
        build_cmd(48, &[2])
    }

    /// Apex 4: enable/disable quick profile switching (`EnableQuickSwitchConfigCommandXInput`).
    pub fn cmd_set_quick_switch(enable: bool) -> [u8; XINPUT_CMD_LEN] {
        build_cmd(162, &[u8::from(enable)])
    }

    /// Apex 4: status bar always on (`EnableScreenStatusBarAlwaysOnCommandXInput`, inverted).
    pub fn cmd_set_status_bar_always_on(enable: bool) -> [u8; XINPUT_CMD_LEN] {
        build_cmd(48, &[3, u8::from(!enable)])
    }

    pub fn cmd_open_key_map() -> [u8; XINPUT_CMD_LEN] {
        build_cmd(24, &[2])
    }

    pub fn cmd_close_macro() -> [u8; XINPUT_CMD_LEN] {
        build_cmd(25, &[])
    }

    /// Parses a 32-byte wired XInput vendor response (`buf[14] == 0xA5`).
    pub fn parse_response(buf: &[u8]) -> Option<XInputResponse> {
        if buf.len() != RESPONSE_LEN || buf[14] != XINPUT_PREFIX {
            return None;
        }
        match buf[15] {
            16 => {
                let mut mac = [0u8; 4];
                mac.copy_from_slice(&buf[17..21]);
                Some(XInputResponse::GamePadInfo {
                    device_id: buf[16],
                    mac,
                    fw_major: buf[21],
                    fw_minor: buf[22],
                    battery: buf[23],
                    cpu_type: buf[24],
                    wired: buf[25] == 1,
                    motion_sensor: buf[26],
                    active_slot_idx: buf[27],
                })
            }
            32 => Some(XInputResponse::CurConfigId { slot_idx: buf[16] }),
            34 => {
                let mut data = [0u8; CHUNK_DATA_LEN];
                data.copy_from_slice(&buf[17..27]);
                Some(XInputResponse::ConfigChunk {
                    pkg_idx: buf[16],
                    data,
                })
            }
            39 => {
                let mut data = [0u8; CHUNK_DATA_LEN];
                data.copy_from_slice(&buf[17..27]);
                Some(XInputResponse::LedChunk {
                    pkg_idx: buf[16],
                    data,
                })
            }
            48 => match buf[16] {
                4 => Some(XInputResponse::SleepSettings {
                    sleep_timeout_min: buf[17],
                    quick_switch_config: buf[18] == 1,
                }),
                2 => Some(XInputResponse::ScreenSettings {
                    status_bar_always_on: buf[17] == 0,
                }),
                _ => None,
            },
            35 | 37 => Some(XInputResponse::StartWriteConfigAck),
            36 => Some(XInputResponse::WriteConfigChunkAck { pkg_idx: buf[16] }),
            40 | 42 => Some(XInputResponse::StartWriteLedAck),
            41 => Some(XInputResponse::WriteLedChunkAck { pkg_idx: buf[16] }),
            80 => match buf[16] {
                2 => Some(XInputResponse::ReadRandomAck {
                    rand_id: u16::from_be_bytes([buf[17], buf[18]]),
                    slot_idx: buf[19],
                }),
                3 => Some(XInputResponse::SaveFlashAck { ok: buf[17] == 1 }),
                5 => Some(XInputResponse::SwitchConfigAck { status: buf[17] }),
                7 => {
                    let mut raw = [0u8; 10];
                    raw.copy_from_slice(&buf[17..27]);
                    Some(XInputResponse::FuncSettings { raw })
                }
                _ => None,
            },
            _ => None,
        }
    }
}

/// Wired DInput (`0x05` Report ID) HID command builders and 32-byte response parsers.
pub mod dinput {
    use super::*;

    /// Decoded 32-byte wired DInput vendor response packet (`buf[0] == 0x04`).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum DInputResponse {
        GamePadInfo {
            device_id: u8,
            active_slot_idx: u8,
            mac: [u8; 4],
            firmware_version: String,
            battery: u8,
        },
        CurConfigId {
            slot_idx: u8,
        },
        ConfigChunk {
            pkg_idx: u8,
            data: [u8; CHUNK_DATA_LEN],
        },
        LedChunk {
            pkg_idx: u8,
            data: [u8; CHUNK_DATA_LEN],
        },
        StartWriteConfigAck,
        WriteConfigChunkAck {
            pkg_idx: u8,
        },
        StartWriteLedAck,
        WriteLedChunkAck {
            pkg_idx: u8,
        },
        FuncSettings {
            raw: [u8; 10],
        },
        ReadRandomAck {
            rand_id: u16,
            slot_idx: u8,
        },
        SaveFlashAck {
            ok: bool,
        },
        SwitchConfigAck {
            ok: bool,
        },
    }

    pub fn cmd_gamepad_info() -> [u8; 12] {
        let mut buf = [0u8; 12];
        buf[0] = DINPUT_REPORT_ID;
        buf[1] = 236;
        buf
    }

    pub fn cmd_get_cur_config_id() -> [u8; 12] {
        let mut buf = [0u8; 12];
        buf[0] = DINPUT_REPORT_ID;
        buf[1] = 235;
        buf[2] = SPECIFY_CONFIG_ID;
        buf
    }

    pub fn cmd_read_config(slot_idx: u8) -> [u8; 12] {
        let mut buf = [0u8; 12];
        buf[0] = DINPUT_REPORT_ID;
        buf[1] = 235;
        buf[2] = slot_idx;
        buf
    }

    pub fn cmd_read_led(slot_idx: u8) -> [u8; 12] {
        let mut buf = [0u8; 12];
        buf[0] = DINPUT_REPORT_ID;
        buf[1] = 229;
        buf[2] = slot_idx;
        buf
    }

    pub fn cmd_get_func_config() -> [u8; 4] {
        let mut buf = [DINPUT_REPORT_ID, 80, 6, 0];
        buf[3] = additive_checksum(&buf[..3]);
        buf
    }

    pub fn cmd_read_random_info(slot_idx: u8) -> [u8; 14] {
        let mut buf = [0u8; 14];
        buf[0] = DINPUT_REPORT_ID;
        buf[1] = 80;
        buf[2] = 2;
        buf[3] = slot_idx;
        buf[4] = additive_checksum(&buf[..4]);
        buf
    }

    pub fn cmd_start_write_config(chunk_count: u8, slot_idx: u8) -> [u8; 14] {
        let mut buf = [0u8; 14];
        buf[0] = DINPUT_REPORT_ID;
        buf[1] = 234;
        buf[2] = chunk_count;
        buf[3] = SPECIFY_CONFIG_ID;
        buf[4] = slot_idx;
        buf
    }

    pub fn cmd_write_config_chunk(pkg_idx: u8, chunk: &[u8; CHUNK_DATA_LEN]) -> [u8; 14] {
        let mut buf = [0u8; 14];
        buf[0] = DINPUT_REPORT_ID;
        buf[1] = 34;
        buf[2..12].copy_from_slice(chunk);
        buf[12] = SPECIFY_CONFIG_ID;
        buf[13] = pkg_idx;
        buf
    }

    pub fn cmd_start_write_led(slot_idx: u8, chunk_count: u8) -> [u8; 14] {
        let mut buf = [0u8; 14];
        buf[0] = DINPUT_REPORT_ID;
        buf[1] = 231;
        buf[2] = slot_idx;
        buf[3] = chunk_count;
        buf
    }

    pub fn cmd_write_led_chunk(pkg_idx: u8, chunk: &[u8; CHUNK_DATA_LEN]) -> [u8; 14] {
        let mut buf = [0u8; 14];
        buf[0] = DINPUT_REPORT_ID;
        buf[1] = 51;
        buf[2..12].copy_from_slice(chunk);
        buf[12] = SPECIFY_CONFIG_ID;
        buf[13] = pkg_idx;
        buf
    }

    pub fn cmd_switch_config(slot_idx: u8) -> [u8; 5] {
        let mut buf = [DINPUT_REPORT_ID, 80, 5, slot_idx, 0];
        buf[4] = additive_checksum(&buf[..4]);
        buf
    }

    pub fn cmd_save_flash_config(rand_id: u16) -> [u8; 15] {
        let mut buf = [0u8; 15];
        buf[0] = DINPUT_REPORT_ID;
        buf[1] = 80;
        buf[2] = 3;
        buf[3] = (rand_id >> 8) as u8;
        buf[4] = (rand_id & 0xFF) as u8;
        buf[5] = additive_checksum(&buf[..5]);
        buf
    }

    pub fn cmd_set_func_config(sub_cmd: u8, value: u8) -> [u8; 5] {
        let mut buf = [DINPUT_REPORT_ID, 80, sub_cmd, value, 0];
        buf[4] = additive_checksum(&buf[..4]);
        buf
    }

    pub fn cmd_set_sleep_time(minutes: u8) -> [u8; 5] {
        let mut buf = [DINPUT_REPORT_ID, 242, 2, minutes, 0];
        buf[4] = additive_checksum(&buf[..4]);
        buf
    }

    pub fn cmd_close_macro() -> [u8; 12] {
        let mut buf = [0u8; 12];
        buf[0] = DINPUT_REPORT_ID;
        buf[1] = 233;
        buf
    }

    /// Parses a 32-byte wired DInput vendor response (`buf[0] == 0x04`).
    pub fn parse_response(buf: &[u8]) -> Option<DInputResponse> {
        if buf.len() != RESPONSE_LEN || buf[0] != DINPUT_RESP_REPORT_ID {
            return None;
        }

        match buf[15] {
            236 => {
                let mut mac = [0u8; 4];
                mac.copy_from_slice(&buf[5..9]);
                let n2 = buf[9] & 0x0F;
                let n3 = buf[9] >> 4;
                let n4 = buf[10] & 0x0F;
                let n5 = buf[10] >> 4;
                Some(DInputResponse::GamePadInfo {
                    device_id: buf[3],
                    active_slot_idx: buf[4],
                    mac,
                    firmware_version: format!("{n5}.{n4}.{n3}.{n2}"),
                    battery: buf[11],
                })
            }
            235 => {
                if buf[3] == SPECIFY_CONFIG_ID {
                    Some(DInputResponse::CurConfigId { slot_idx: buf[5] })
                } else {
                    let mut data = [0u8; CHUNK_DATA_LEN];
                    data.copy_from_slice(&buf[5..15]);
                    Some(DInputResponse::ConfigChunk {
                        pkg_idx: buf[3],
                        data,
                    })
                }
            }
            229 => {
                let mut data = [0u8; CHUNK_DATA_LEN];
                data.copy_from_slice(&buf[5..15]);
                Some(DInputResponse::LedChunk {
                    pkg_idx: buf[3],
                    data,
                })
            }
            234 | 239 => {
                if buf[3] == 0xFF || buf[3] == 0 {
                    Some(DInputResponse::StartWriteConfigAck)
                } else {
                    Some(DInputResponse::WriteConfigChunkAck { pkg_idx: buf[3] })
                }
            }
            34 => Some(DInputResponse::WriteConfigChunkAck { pkg_idx: buf[3] }),
            231 | 230 => {
                if buf[3] == 0xFF || buf[3] == 0 {
                    Some(DInputResponse::StartWriteLedAck)
                } else {
                    Some(DInputResponse::WriteLedChunkAck { pkg_idx: buf[3] })
                }
            }
            51 => Some(DInputResponse::WriteLedChunkAck { pkg_idx: buf[3] }),
            0 if buf[3] == 80 && buf[1] != 0xFE => match buf[4] {
                2 => Some(DInputResponse::ReadRandomAck {
                    rand_id: u16::from_be_bytes([buf[5], buf[6]]),
                    slot_idx: buf[7],
                }),
                3 => Some(DInputResponse::SaveFlashAck { ok: buf[5] == 1 }),
                5 => Some(DInputResponse::SwitchConfigAck { ok: buf[5] == 0 }),
                6 => {
                    let mut raw = [0u8; 10];
                    raw.copy_from_slice(&buf[5..15]);
                    Some(DInputResponse::FuncSettings { raw })
                }
                _ => None,
            },
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn additive_checksum_wraps_mod_256() {
        assert_eq!(additive_checksum(&[0xA5, 0x50, 0x05, 0x02]), 0xFC);
        assert_eq!(additive_checksum(&[0xFF, 0x02]), 0x01);
    }

    #[test]
    fn live_force_trigger_commands_match_vendor_layout() {
        use crate::model::{LiveTriggerEffect as E, TriggerSide};
        let head = |c: [u8; 15]| c[..11].to_vec();
        // A5 30 06 <apply=0 preview> <side> <mode> <params...>
        assert_eq!(
            head(xinput::cmd_force_trigger(TriggerSide::Left, &E::Off, false)),
            vec![0xA5, 0x30, 6, 0, 1, 0, 0, 0, 0, 0, 0]
        );
        let race = E::Race { stroke: 40, resistance: 0, match_stroke: true };
        assert_eq!(
            head(xinput::cmd_force_trigger(TriggerSide::Right, &race, false)),
            vec![0xA5, 0x30, 6, 0, 2, 1, 40, 1, 1, 0, 0],
            "resistance is raised to 1"
        );
        let sniper = E::Sniper { stroke: 0, pressure: 1, strength: 50, frequency: 15, match_stroke: false };
        assert_eq!(
            head(xinput::cmd_force_trigger(TriggerSide::Left, &sniper, false)),
            vec![0xA5, 0x30, 6, 0, 1, 2, 0, 1, 50, 15, 0]
        );
        let recoil = E::Recoil { stroke: 50, recoil_stroke: 30, strength: 9, match_stroke: true };
        assert_eq!(
            head(xinput::cmd_force_trigger(TriggerSide::Left, &recoil, false)),
            vec![0xA5, 0x30, 6, 0, 1, 3, 50, 30, 9, 0, 1]
        );
        let lock = E::Lock { stroke: 60, strength: 0, match_stroke: false };
        assert_eq!(
            head(xinput::cmd_force_trigger(TriggerSide::Left, &lock, false)),
            vec![0xA5, 0x30, 6, 0, 1, 4, 60, 0, 0, 0, 0]
        );
        let vib = E::Vibration { stroke: 0, pressure: 0, strength: 0, frequency: 0, match_stroke: false };
        assert_eq!(
            head(xinput::cmd_force_trigger(TriggerSide::Right, &vib, true)),
            vec![0xA5, 0x30, 6, 1, 2, 5, 0, 1, 1, 1, 0]
        );
        validate_safe_command(&xinput::cmd_force_trigger(TriggerSide::Left, &race, false))
            .expect("not firewalled");
    }

    #[test]
    fn apex4_setting_commands_and_replies() {
        assert_eq!(&xinput::cmd_read_sleep_settings()[..3], &[0xA5, 0x30, 0x04]);
        assert_eq!(&xinput::cmd_read_screen_settings()[..3], &[0xA5, 0x30, 0x02]);
        assert_eq!(&xinput::cmd_set_sleep_time(180)[..4], &[0xA5, 0x30, 0x05, 180]);
        assert_eq!(&xinput::cmd_set_quick_switch(true)[..3], &[0xA5, 0xA2, 1]);
        assert_eq!(&xinput::cmd_set_quick_switch(false)[..3], &[0xA5, 0xA2, 0]);
        // Status bar flag is inverted on the wire: 0 = always on.
        assert_eq!(&xinput::cmd_set_status_bar_always_on(true)[..4], &[0xA5, 0x30, 0x03, 0]);
        assert_eq!(&xinput::cmd_set_status_bar_always_on(false)[..4], &[0xA5, 0x30, 0x03, 1]);
        for cmd in [
            xinput::cmd_read_sleep_settings(),
            xinput::cmd_set_quick_switch(true),
            xinput::cmd_set_status_bar_always_on(true),
        ] {
            assert_eq!(cmd[14], (cmd[..14].iter().map(|&b| u32::from(b)).sum::<u32>() & 0xFF) as u8);
            validate_safe_command(&cmd).expect("not firewalled");
        }

        // Live Apex 4 replies (FW 6.8.3.7)
        let mut sleep = [0u8; RESPONSE_LEN];
        sleep[14..19].copy_from_slice(&[0xA5, 0x30, 0x04, 0x0F, 0x00]);
        assert_eq!(
            xinput::parse_response(&sleep),
            Some(xinput::XInputResponse::SleepSettings {
                sleep_timeout_min: 15,
                quick_switch_config: false,
            })
        );
        let mut screen = [0u8; RESPONSE_LEN];
        screen[14..18].copy_from_slice(&[0xA5, 0x30, 0x02, 0x00]);
        assert_eq!(
            xinput::parse_response(&screen),
            Some(xinput::XInputResponse::ScreenSettings {
                status_bar_always_on: true,
            })
        );
    }

    #[test]
    fn xinput_commands_encode_exact_bytes_and_checksum() {
        let info = xinput::cmd_gamepad_info();
        assert_eq!(info[0], 0xA5);
        assert_eq!(info[1], 16);
        assert_eq!(info[14], (0xA5u16 + 16) as u8);

        let chunk = xinput::cmd_write_config_chunk(7, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(chunk[0], 0xA5);
        assert_eq!(chunk[1], 36);
        assert_eq!(&chunk[2..12], &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(chunk[12], 0xA0);
        assert_eq!(chunk[13], 7);
        assert_eq!(chunk[14], additive_checksum(&chunk[..14]));

        let save = xinput::cmd_save_flash_config(0x1234);
        assert_eq!(&save[..5], &[0xA5, 80, 3, 0x12, 0x34]);
        assert_eq!(save[14], additive_checksum(&save[..14]));

        let func = xinput::cmd_get_func_config();
        assert_eq!(&func[..4], &[0xA5, 80, 7, 0]);
        assert_eq!(func[14], additive_checksum(&func[..14]));

        let rand_all = xinput::cmd_read_all_config_random_ids();
        assert_eq!(&rand_all[..4], &[0xA5, 80, 4, 0]);
        assert_eq!(rand_all[14], additive_checksum(&rand_all[..14]));
    }

    #[test]
    fn dinput_commands_match_dongle_command_spec() {
        assert_eq!(
            dinput::cmd_gamepad_info(),
            [5, 236, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            dinput::cmd_start_write_led(2, 50),
            [5, 231, 2, 50, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        let get_func = dinput::cmd_get_func_config();
        assert_eq!(get_func, [5, 80, 6, 91]);

        let rand_cmd = dinput::cmd_read_random_info(1);
        assert_eq!(&rand_cmd[..5], &[5, 80, 2, 1, 88]);

        let save = dinput::cmd_save_flash_config(0xAB12);
        assert_eq!(&save[..6], &[5, 80, 3, 0xAB, 0x12, 0x15]);
    }

    #[test]
    fn response_parsers_decode_xinput_and_dinput_packets() {
        let mut xb = [0u8; RESPONSE_LEN];
        xb[14] = 0xA5;
        xb[15] = 34;
        xb[16] = 12;
        xb[17..27].copy_from_slice(&[9, 8, 7, 6, 5, 4, 3, 2, 1, 0]);
        assert_eq!(
            xinput::parse_response(&xb),
            Some(xinput::XInputResponse::ConfigChunk {
                pkg_idx: 12,
                data: [9, 8, 7, 6, 5, 4, 3, 2, 1, 0],
            })
        );

        let mut xb_func = [0u8; RESPONSE_LEN];
        xb_func[14] = 0xA5;
        xb_func[15] = 80;
        xb_func[16] = 7;
        xb_func[17..27].copy_from_slice(&[1, 0, 0, 15, 1, 1, 3, 14, 0, 1]);
        assert_eq!(
            xinput::parse_response(&xb_func),
            Some(xinput::XInputResponse::FuncSettings {
                raw: [1, 0, 0, 15, 1, 1, 3, 14, 0, 1],
            })
        );

        let mut db = [0u8; RESPONSE_LEN];
        db[0] = 0x04;
        db[3] = 2;
        db[4] = 1;
        db[5..9].copy_from_slice(&[0xAA, 0xBB, 0xCC, 0xDD]);
        db[9] = 0x23;
        db[10] = 0x41;
        db[11] = 95;
        db[3] = 85;
        db[15] = 236;
        assert_eq!(
            dinput::parse_response(&db),
            Some(dinput::DInputResponse::GamePadInfo {
                device_id: 85,
                active_slot_idx: 1,
                mac: [0xAA, 0xBB, 0xCC, 0xDD],
                firmware_version: "4.1.2.3".into(),
                battery: 95,
            })
        );
    }

    #[test]
    fn dinput_chunk_80_does_not_collide_with_0x50_commands() {
        // Config chunk index 80 (0x50) captured from Vader 4 Pro FW 6.9.3.3.
        let mut chunk80 = [0u8; RESPONSE_LEN];
        chunk80[0] = 0x04;
        chunk80[1] = 0xFF;
        chunk80[2] = 0xF0;
        chunk80[3] = 80;
        chunk80[4] = 0xFF;
        chunk80[5..15].copy_from_slice(&[0x00, 0x00, 0x00, 0x32, 0x3E, 0x4B, 0x57, 0x64, 0x70, 0x7D]);
        chunk80[15] = 235;
        assert_eq!(
            dinput::parse_response(&chunk80),
            Some(dinput::DInputResponse::ConfigChunk {
                pkg_idx: 80,
                data: [0x00, 0x00, 0x00, 0x32, 0x3E, 0x4B, 0x57, 0x64, 0x70, 0x7D],
            })
        );

        // WriteConfigChunkAck for chunk 79 has expected_ack = 80 (0x50).
        let mut ack80 = [0u8; RESPONSE_LEN];
        ack80[0] = 0x04;
        ack80[1] = 0xFF;
        ack80[2] = 0xF0;
        ack80[3] = 80;
        ack80[15] = 34;
        assert_eq!(
            dinput::parse_response(&ack80),
            Some(dinput::DInputResponse::WriteConfigChunkAck { pkg_idx: 80 })
        );

        // True 0x50 replies have buf[15] == 0 and buf[1] != 0xFE.
        let mut func = [0u8; RESPONSE_LEN];
        func[0] = 0x04;
        func[1] = 0xFF;
        func[2] = 0xF0;
        func[3] = 80;
        func[4] = 6;
        func[5..15].copy_from_slice(&[0x00, 0x00, 0x00, 0x0F, 0x00, 0x01, 0x02, 0x11, 0x01, 0x00]);
        assert_eq!(
            dinput::parse_response(&func),
            Some(dinput::DInputResponse::FuncSettings {
                raw: [0x00, 0x00, 0x00, 0x0F, 0x00, 0x01, 0x02, 0x11, 0x01, 0x00],
            })
        );

        let mut rand_ack = [0u8; RESPONSE_LEN];
        rand_ack[0] = 0x04;
        rand_ack[1] = 0xFF;
        rand_ack[2] = 0xF0;
        rand_ack[3] = 80;
        rand_ack[4] = 2;
        rand_ack[5..8].copy_from_slice(&[0x12, 0x34, 1]);
        assert_eq!(
            dinput::parse_response(&rand_ack),
            Some(dinput::DInputResponse::ReadRandomAck {
                rand_id: 0x1234,
                slot_idx: 1,
            })
        );

        let mut save_ack = [0u8; RESPONSE_LEN];
        save_ack[0] = 0x04;
        save_ack[1] = 0xFF;
        save_ack[2] = 0xF0;
        save_ack[3] = 80;
        save_ack[4] = 3;
        save_ack[5] = 1;
        assert_eq!(
            dinput::parse_response(&save_ack),
            Some(dinput::DInputResponse::SaveFlashAck { ok: true })
        );

        let mut switch_ack = [0u8; RESPONSE_LEN];
        switch_ack[0] = 0x04;
        switch_ack[1] = 0xFF;
        switch_ack[2] = 0xF0;
        switch_ack[3] = 80;
        switch_ack[4] = 5;
        switch_ack[5] = 0;
        assert_eq!(
            dinput::parse_response(&switch_ack),
            Some(dinput::DInputResponse::SwitchConfigAck { ok: true })
        );

        // Idle sensor reports (buf[1] == 0xFE) must never be misread as 0x50 replies.
        let mut idle = [0u8; RESPONSE_LEN];
        idle[0] = 0x04;
        idle[1] = 0xFE;
        idle[2] = 0x66;
        idle[3] = 80;
        idle[4] = 6;
        idle[15] = 0;
        assert_eq!(dinput::parse_response(&idle), None);
    }

    #[test]
    fn dinput_write_acks_use_0xea_and_0xe7_with_1_based_chunk_index() {
        // Live StartWriteConfigAck captured from Vader 4 Pro FW 6.9.3.3.
        let mut start_cfg = [0u8; RESPONSE_LEN];
        start_cfg[..16].copy_from_slice(&[
            0x04, 0xFF, 0xF0, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0xEA,
        ]);
        assert_eq!(
            dinput::parse_response(&start_cfg),
            Some(dinput::DInputResponse::StartWriteConfigAck)
        );

        // Live WriteConfigChunkAck for chunk 0 (1-based pkg_idx = 1).
        let mut cfg_ack0 = [0u8; RESPONSE_LEN];
        cfg_ack0[..16].copy_from_slice(&[
            0x04, 0xFF, 0xF0, 0x01, 0x0A, 0x01, 0x03, 0x54, 0x20, 0x04, 0x28, 0xA0, 0x00, 0x00,
            0xFF, 0xEA,
        ]);
        assert_eq!(
            dinput::parse_response(&cfg_ack0),
            Some(dinput::DInputResponse::WriteConfigChunkAck { pkg_idx: 1 })
        );

        // WriteConfigChunkAck for chunk 79 (buf[3] = 80 = 0x50).
        let mut cfg_ack79 = [0u8; RESPONSE_LEN];
        cfg_ack79[0] = 0x04;
        cfg_ack79[1] = 0xFF;
        cfg_ack79[2] = 0xF0;
        cfg_ack79[3] = 80;
        cfg_ack79[4] = 0x0A;
        cfg_ack79[15] = 0xEA;
        assert_eq!(
            dinput::parse_response(&cfg_ack79),
            Some(dinput::DInputResponse::WriteConfigChunkAck { pkg_idx: 80 })
        );

        // LED start and chunk ACKs (0xE7 = 231).
        let mut start_led = [0u8; RESPONSE_LEN];
        start_led[0] = 0x04;
        start_led[1] = 0xFF;
        start_led[2] = 0xF0;
        start_led[3] = 0xFF;
        start_led[4] = 0xFF;
        start_led[15] = 0xE7;
        assert_eq!(
            dinput::parse_response(&start_led),
            Some(dinput::DInputResponse::StartWriteLedAck)
        );

        let mut led_ack0 = [0u8; RESPONSE_LEN];
        led_ack0[0] = 0x04;
        led_ack0[1] = 0xFF;
        led_ack0[2] = 0xF0;
        led_ack0[3] = 0x01;
        led_ack0[4] = 0x0A;
        led_ack0[15] = 0xE7;
        assert_eq!(
            dinput::parse_response(&led_ack0),
            Some(dinput::DInputResponse::WriteLedChunkAck { pkg_idx: 1 })
        );
    }

    #[test]
    fn firewall_blocks_all_dangerous_firmware_and_factory_opcodes() {
        let dangerous = [
            xinput::build_cmd(48, &[11]),
            xinput::build_cmd(48, &[12]),
            xinput::build_cmd(48, &[15]),
            xinput::build_cmd(64, &[1]),
            xinput::build_cmd(80, &[15, 85, 0, 0]),
        ];
        for pkt in dangerous {
            assert!(validate_safe_command(&pkt).is_err());
        }

        for cmd in [244u8, 245, 246] {
            let pkt = [DINPUT_REPORT_ID, cmd, 1, 0];
            assert!(validate_safe_command(&pkt).is_err());
        }

        assert!(validate_safe_command(&xinput::cmd_gamepad_info()).is_ok());
        assert!(validate_safe_command(&dinput::cmd_gamepad_info()).is_ok());
    }
}
