//! The lights of a HyperX Alloy Origins keyboard and a wired Glorious Model O mouse.

use crate::config::Tone;
use serde::{Deserialize, Serialize};
use windows::{
    Win32::Devices::{
        DeviceAndDriverInstallation::{CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW, CR_SUCCESS},
        HumanInterfaceDevice::HidD_GetHidGuid,
    },
    core::PCWSTR,
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lighting {
    pub keyboard: Light,
    pub mouse: Light,
    /// Off during goodnight.
    pub sleeps: bool,
}

impl Default for Lighting {
    fn default() -> Self {
        Self { keyboard: Light::default(), mouse: Light::default(), sleeps: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Light {
    /// Otherwise the device is left alone.
    pub on: bool,
    pub glow: Glow,
    pub color: Tone,
    /// 0 to 1.
    pub brightness: f32,
    pub speed: Speed,
}

impl Default for Light {
    fn default() -> Self {
        Self { on: false, glow: Glow::Still, color: Tone::Windows, brightness: 1.0, speed: Speed::Normal }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Glow {
    Off,
    Still,
    Breathe,
    /// Everything goes through all colours together.
    Cycle,
    /// All colours at once, moving along.
    Rainbow,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    Slow = 1,
    Normal = 2,
    Fast = 3,
}

impl Light {
    /// The colour after `time` seconds at `x`, from 0 at the left to 1 at the right. `rgb` is what `color` stands for.
    pub fn at(&self, rgb: [u8; 3], x: f32, time: f64) -> [u8; 3] {
        let time = time * [0.5, 1.0, 2.0][self.speed as usize - 1];
        let part = match self.glow {
            Glow::Off => 0.0,
            Glow::Breathe => (0.5 - 0.5 * (time * std::f64::consts::TAU / 4.0).cos()) as f32,
            _ => 1.0,
        };
        let [r, g, b] = match self.glow {
            Glow::Cycle => hue((time / 12.0).rem_euclid(1.0) as f32),
            Glow::Rainbow => hue((x as f64 - time / 4.0).rem_euclid(1.0) as f32),
            _ => rgb,
        };
        [r, g, b].map(|c| (c as f32 * part * self.brightness.clamp(0.0, 1.0)).round() as u8)
    }
}

fn hue(h: f32) -> [u8; 3] {
    [0.0, 4.0, 2.0].map(|shift| {
        let k = (h * 6.0 + shift) % 6.0;
        (((k - 3.0).abs() - 1.0).clamp(0.0, 1.0) * 255.0).round() as u8
    })
}

pub const KEYBOARD: &str = "vid_03f0&pid_0591&mi_03";
/// Takes the mouse's settings, and the one that takes commands.
pub const MOUSE: [&str; 2] = ["vid_258a&pid_0036&mi_01&col03", "vid_258a&pid_0036&mi_01&col05"];

/// The path to open a connected device by, of which `part` is a part.
pub fn find(part: &str) -> Option<String> {
    unsafe {
        let (guid, mut size) = (HidD_GetHidGuid(), 0);
        let present = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
        if CM_Get_Device_Interface_List_SizeW(&mut size, &guid, PCWSTR::null(), present) != CR_SUCCESS {
            return None;
        }
        let mut all = vec![0; size as usize];
        if CM_Get_Device_Interface_ListW(&guid, PCWSTR::null(), &mut all, present) != CR_SUCCESS {
            return None;
        }
        String::from_utf16_lossy(&all).split('\0').find(|p| p.to_lowercase().contains(part)).map(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_follow_the_effect() {
        let teal = [0, 200, 100];
        let l = Light { brightness: 0.5, ..Default::default() };
        assert_eq!(l.at(teal, 0.3, 7.0), [0, 100, 50]);
        assert_eq!(Light { glow: Glow::Off, ..l }.at(teal, 0.3, 7.0), [0; 3]);
        let breathe = Light { glow: Glow::Breathe, brightness: 1.0, ..l };
        assert_eq!((breathe.at(teal, 0.0, 0.0), breathe.at(teal, 0.0, 2.0)), ([0; 3], teal));
        let rainbow = Light { glow: Glow::Rainbow, brightness: 1.0, ..l };
        assert_eq!([0.0, 1.0 / 3.0, 2.0 / 3.0].map(|x| rainbow.at(teal, x, 0.0)), [[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
        // For as long as the PC runs, without getting coarse.
        assert_ne!(rainbow.at(teal, 0.0, 3e7), rainbow.at(teal, 0.0, 3e7 + 0.1));
    }
}
