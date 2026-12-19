use std::ffi::OsStr;
use std::process::Command;

const GIB: u64 = 1 << 30;

pub(crate) fn native_command(program: impl AsRef<OsStr>) -> Command {
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    if MacHardware::detect().apple_silicon {
        let mut command = Command::new("/usr/bin/arch");
        command.arg("-arm64").arg(program);
        return command;
    }
    Command::new(program)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MacHardware {
    pub apple_silicon: bool,
    pub memory: Option<u64>,
}

impl MacHardware {
    pub fn detect() -> Self {
        #[cfg(target_os = "macos")]
        {
            fn sysctl(name: &str) -> Option<u64> {
                let result = Command::new("/usr/sbin/sysctl")
                    .args(["-n", name])
                    .output()
                    .ok()?;
                if !result.status.success() {
                    return None;
                }
                std::str::from_utf8(&result.stdout)
                    .ok()?
                    .trim()
                    .parse()
                    .ok()
            }

            Self {
                // hw.optional.arm64 also identifies Apple silicon under Rosetta.
                apple_silicon: cfg!(target_arch = "aarch64")
                    || sysctl("hw.optional.arm64") == Some(1)
                    || sysctl("sysctl.proc_translated") == Some(1),
                memory: sysctl("hw.memsize").filter(|&bytes| bytes > 0),
            }
        }
        #[cfg(not(target_os = "macos"))]
        Self::default()
    }

    pub fn writer_model(self, default: &'static str) -> &'static str {
        match (self.apple_silicon, self.memory) {
            (true, Some(bytes)) if bytes <= 16 * GIB => "mlx-community/Qwen3.5-2B-4bit",
            (true, Some(bytes)) if bytes < 32 * GIB => "mlx-community/Qwen3.5-4B-4bit",
            _ => default,
        }
    }

    pub fn share_memory_between_models(self) -> bool {
        matches!((self.apple_silicon, self.memory), (true, Some(bytes)) if bytes < 32 * GIB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writer_policy_uses_memory_not_chip_generation() {
        for (gib, size, unload) in [
            (8, "Qwen3.5-2B-4bit", true),
            (16, "Qwen3.5-2B-4bit", true),
            (18, "Qwen3.5-4B-4bit", true),
            (24, "Qwen3.5-4B-4bit", true),
            (32, "9B", false),
            (64, "9B", false),
        ] {
            let mac = MacHardware {
                apple_silicon: true,
                memory: Some(gib * GIB),
            };
            assert!(mac.writer_model("9B").ends_with(size));
            assert_eq!(mac.share_memory_between_models(), unload);
        }
        for mac in [
            MacHardware {
                apple_silicon: true,
                memory: None,
            },
            MacHardware {
                apple_silicon: false,
                memory: Some(16 * GIB),
            },
        ] {
            assert_eq!(mac.writer_model("9B"), "9B");
            assert!(!mac.share_memory_between_models());
        }
    }
}
