use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Theme {
    pub background: u32,
    pub surface: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub success: u32,
    pub warning: u32,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: 0xF2F2F7,
            surface: 0xFFFFFF,
            text: 0x17171C,
            muted: 0x6C6C78,
            accent: 0x5B7CFA,
            success: 0x2DA84F,
            warning: 0xE09B23,
        }
    }
}
