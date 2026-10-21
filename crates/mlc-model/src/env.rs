use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Operating system names as used by Minecraft metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OsName {
    Windows,
    Linux,
    Osx,
}

impl OsName {
    pub fn as_str(self) -> &'static str {
        match self {
            OsName::Windows => "windows",
            OsName::Linux => "linux",
            OsName::Osx => "osx",
        }
    }

    pub fn current() -> Option<Self> {
        match std::env::consts::OS {
            "windows" => Some(OsName::Windows),
            "linux" => Some(OsName::Linux),
            "macos" => Some(OsName::Osx),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arch {
    X86,
    X86_64,
    Arm64,
    Other,
}

impl Arch {
    pub fn current() -> Self {
        match std::env::consts::ARCH {
            "x86" => Arch::X86,
            "x86_64" => Arch::X86_64,
            "aarch64" => Arch::Arm64,
            _ => Arch::Other,
        }
    }

    /// The value found in `os.arch` rules and `${arch}` natives templates.
    pub fn as_str(self) -> &'static str {
        match self {
            Arch::X86 => "x86",
            Arch::X86_64 => "x86_64",
            Arch::Arm64 => "arm64",
            Arch::Other => "other",
        }
    }

    /// Natives classifier suffix: 32-bit x86 gets `32`, everything else `64`.
    pub fn native_bits(self) -> &'static str {
        match self {
            Arch::X86 => "32",
            _ => "64",
        }
    }
}

/// Everything rule evaluation depends on.
#[derive(Debug, Clone)]
pub struct Environment {
    pub os: OsName,
    pub arch: Arch,
    pub os_version: Option<String>,
    pub features: BTreeMap<String, bool>,
}

impl Environment {
    pub fn current() -> Self {
        Self {
            os: OsName::current().unwrap_or(OsName::Linux),
            arch: Arch::current(),
            os_version: None,
            features: BTreeMap::new(),
        }
    }

    /// Environment used by tests and CI fixtures.
    pub fn fixed(os: OsName, arch: Arch) -> Self {
        Self {
            os,
            arch,
            os_version: None,
            features: BTreeMap::new(),
        }
    }

    pub fn with_feature(mut self, name: &str, value: bool) -> Self {
        self.features.insert(name.to_string(), value);
        self
    }

    pub fn os_name(&self) -> &'static str {
        self.os.as_str()
    }
}
