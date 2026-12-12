"""Structural checks for the shipped product design.

These read DESIGN.md and fail if a required decision is missing from the
section that owns it. They do not restate the design in the test.
"""

from __future__ import annotations

import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DESIGN = ROOT / "DESIGN.md"

SECTIONS = ("Workflow", "Interface", "Inference", "Languages")


def load() -> str:
    text = DESIGN.read_text(encoding="utf-8")
    if not text.startswith("# Music Studio"):
        raise AssertionError("design document has no product title")
    return text


def section(text: str, name: str) -> str:
    heading = f"## {name}\n"
    start = text.find(heading)
    if start < 0:
        raise AssertionError(f"missing section {name}")
    rest = text[start + len(heading) :]
    nxt = rest.find("\n## ")
    return rest if nxt < 0 else rest[:nxt]


class DesignDocumentTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.text = load()
        cls.parts = {name: section(cls.text, name) for name in SECTIONS}

    def test_single_design_document(self) -> None:
        designs = list(ROOT.glob("DESIGN.md"))
        self.assertEqual(designs, [DESIGN])
        self.assertGreater(len(self.text), 4000)
        for name in SECTIONS:
            self.assertIn(name, self.parts)
            self.assertGreater(len(self.parts[name]), 800, name)

    def test_workflow_matches_the_model_path(self) -> None:
        body = self.parts["Workflow"]
        required = [
            "# Caption",
            "# Lyric",
            "Empty lyrics mean an instrumental",
            "tempo, key, metre, duration, language",
            "ABC notation",
            "25 music tokens per second",
            "32,768",
            "DiT 128×25 fps",
            "128 channels at 25 frames per second",
            "48 kHz stereo",
            "600 seconds",
            "10 minute",
            "768 frames",
            "30.72",
            "Listen-while-generating",
            "redo-from-a-bar",
            "bpm, key, and metre",
            "SheetSage2",
            "only when the audio has no score",
            "never runs SheetSage2 on a song that already has a score",
            "Library",
            "WAV, FLAC, and MP3",
            "ABC",
            "MIDI",
            "MusicXML",
            "seed",
        ]
        for phrase in required:
            self.assertIn(phrase, body, phrase)

    def test_interface_is_one_gpui_surface(self) -> None:
        body = self.parts["Interface"]
        for phrase in (
            "GPUI",
            "macOS",
            "Windows",
            "Linux",
            "The first screen is the prompt",
            "progressive disclosure",
            "rejects a traditional multi-panel DAW as the default UI",
            "Not a web view",
            "does not import MLX",
            "30.72 s / 768 frames",
        ):
            self.assertIn(phrase, body, phrase)
        self.assertIn("用一句话写一首歌", body)
        self.assertIn("A song, in one sentence.", body)

    def test_inference_picks_engines_by_hardware(self) -> None:
        body = self.parts["Inference"]
        for phrase in (
            "Performance is the highest metric",
            "time-to-first-audio",
            "generation throughput",
            "Apple silicon",
            "MLX",
            "DSpark",
            "NVIDIA",
            "vLLM",
            "nanovllm",
            "PyTorch",
            "AMD",
            "llama.cpp",
            "ggml",
            "Vulkan",
            "CPU",
            "Only where it speeds that stage",
            "custom inference engine",
            "only after it beats the official backend",
            "not described as faster",
            "25 music tokens per second",
            "48 kHz stereo",
            "empty means instrumental",
        ):
            self.assertIn(phrase, body, phrase)

    def test_languages_ship_en_zh_and_defer_the_rest(self) -> None:
        body = self.parts["Languages"]
        for phrase in (
            "English and Chinese",
            "zh-Hans",
            "Ethnologue 2025",
            "https://en.wikipedia.org/wiki/List_of_languages_by_total_number_of_speakers",
            "Hindi",
            "Spanish",
            "Modern Standard Arabic",
            "French",
            "Bengali",
            "Portuguese",
            "Not translated in this design.",
            "do not concatenate fragments",
            "right to left",
        ):
            self.assertIn(phrase, body, phrase)
        # The six deferred languages are marked not-translated, not given a column of copy.
        deferred = (
            "Hindi",
            "Spanish",
            "Modern Standard Arabic",
            "French",
            "Bengali",
            "Portuguese",
        )
        for language in deferred:
            line = next(row for row in body.splitlines() if row.startswith(f"| ") and f"| {language} |" in row)
            self.assertIn("Not translated in this design.", line, language)
        catalog = body.split("### Copy that ships", 1)[1].split("### Adding a language", 1)[0]
        for language in deferred:
            self.assertNotIn(language, catalog, language)


if __name__ == "__main__":
    unittest.main()
