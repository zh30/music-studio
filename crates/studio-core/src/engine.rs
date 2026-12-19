//! Which documented ACE-Music-V1-Flash backend a machine uses.
//!
//! This function does not load a runtime. The inference process calls it when
//! it starts. The window does not.

use serde::{Deserialize, Serialize};

use crate::request::MUSIC_TOKENS_PER_SECOND;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Machine {
    AppleSilicon,
    Nvidia,
    Amd,
    /// Vulkan or CPU, including a Mac that is not Apple silicon.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageModel {
    Mlx,
    Vllm,
    Transformers,
    Nanovllm,
    LlamaCpp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioPath {
    Mlx,
    Pytorch,
    Ggml,
}

/// How DSpark is used. It never changes the song. It only proposes tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Draft {
    /// MLX on Apple silicon. The drafter is on.
    On,
    /// The drafter can be attached, and stays off until this machine measures a faster stage.
    OffUntilMeasured,
    /// The selected runtime does not run a drafter.
    Unavailable,
    /// llama.cpp: draft the plan and the score, not the music tokens, until a measurement says otherwise.
    TextUntilMeasured,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Engine {
    pub language_model: LanguageModel,
    pub audio: AudioPath,
    pub draft: Draft,
}

pub fn engine_for(machine: Machine) -> Engine {
    match machine {
        Machine::AppleSilicon => Engine {
            language_model: LanguageModel::Mlx,
            audio: AudioPath::Mlx,
            draft: Draft::On,
        },
        Machine::Nvidia => Engine {
            language_model: LanguageModel::Vllm,
            audio: AudioPath::Pytorch,
            draft: Draft::OffUntilMeasured,
        },
        Machine::Amd => Engine {
            language_model: LanguageModel::Nanovllm,
            audio: AudioPath::Pytorch,
            draft: Draft::Unavailable,
        },
        Machine::Other => Engine {
            language_model: LanguageModel::LlamaCpp,
            audio: AudioPath::Ggml,
            draft: Draft::TextUntilMeasured,
        },
    }
}

/// Music tokens stay at the model's rate on every backend.
pub fn music_token_rate(_engine: Engine) -> u32 {
    MUSIC_TOKENS_PER_SECOND
}

/// Classify a machine from facts the inference process collected.
/// Apple silicon wins over a GPU flag, because that Mac runs MLX.
pub fn machine_from_probe(arch: &str, os: &str, nvidia: bool, amd: bool) -> Machine {
    let arch = arch.trim().to_ascii_lowercase();
    let apple = os.eq_ignore_ascii_case("macos") && matches!(arch.as_str(), "aarch64" | "arm64");
    if apple {
        Machine::AppleSilicon
    } else if nvidia {
        Machine::Nvidia
    } else if amd {
        Machine::Amd
    } else {
        Machine::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_silicon_uses_mlx_and_the_drafter() {
        let engine = engine_for(Machine::AppleSilicon);
        assert_eq!(engine.language_model, LanguageModel::Mlx);
        assert_eq!(engine.audio, AudioPath::Mlx);
        assert_eq!(engine.draft, Draft::On);
    }

    #[test]
    fn nvidia_uses_pytorch_with_vllm_and_does_not_assume_the_drafter() {
        let engine = engine_for(Machine::Nvidia);
        assert_eq!(engine.language_model, LanguageModel::Vllm);
        assert_eq!(engine.audio, AudioPath::Pytorch);
        assert_eq!(engine.draft, Draft::OffUntilMeasured);
    }

    #[test]
    fn amd_uses_pytorch_with_nanovllm_and_no_drafter() {
        let engine = engine_for(Machine::Amd);
        assert_eq!(engine.language_model, LanguageModel::Nanovllm);
        assert_eq!(engine.audio, AudioPath::Pytorch);
        assert_eq!(engine.draft, Draft::Unavailable);
    }

    #[test]
    fn other_machines_use_llama_cpp_and_ggml() {
        let engine = engine_for(Machine::Other);
        assert_eq!(engine.language_model, LanguageModel::LlamaCpp);
        assert_eq!(engine.audio, AudioPath::Ggml);
        assert_eq!(engine.draft, Draft::TextUntilMeasured);
    }

    #[test]
    fn a_probe_picks_one_backend_for_the_machine() {
        assert_eq!(
            machine_from_probe("aarch64", "macos", false, false),
            Machine::AppleSilicon
        );
        assert_eq!(
            machine_from_probe("arm64", "macos", true, true),
            Machine::AppleSilicon
        );
        assert_eq!(
            machine_from_probe("x86_64", "linux", true, true),
            Machine::Nvidia
        );
        assert_eq!(
            machine_from_probe("x86_64", "linux", false, true),
            Machine::Amd
        );
        assert_eq!(
            machine_from_probe("x86_64", "macos", false, false),
            Machine::Other
        );
        assert_eq!(
            machine_from_probe("aarch64", "linux", false, false),
            Machine::Other
        );
    }

    #[test]
    fn every_backend_keeps_the_model_token_rate() {
        for machine in [
            Machine::AppleSilicon,
            Machine::Nvidia,
            Machine::Amd,
            Machine::Other,
        ] {
            assert_eq!(music_token_rate(engine_for(machine)), 25);
        }
    }
}
