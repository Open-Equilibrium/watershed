from itertools import product
import unittest
from pathlib import Path
from scripts import design_tokens as TOKENS


def channels(css_color, backdrop=(0.0, 0.0, 0.0)):
    match = TOKENS.COLOR.fullmatch(css_color.strip())
    if match.group(1):
        values, alpha = [int(match.group(1)[i:i + 2], 16) / 255 for i in (0, 2, 4)], 1.0
    else:
        values, alpha = [int(match.group(i)) / 255 for i in (2, 3, 4)], float(match.group(5))
    return [value * alpha + under * (1 - alpha) for value, under in zip(values, backdrop)]


def luminance(rgb):
    linear = [c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in rgb]
    return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]


def text_contrast(tokens, tone, background):
    surface = channels(tokens[background], channels(tokens["card"]))
    light, dark = sorted(map(luminance, (channels(tokens[tone], surface), surface)), reverse=True)
    return (light + 0.05) / (dark + 0.05)


class DesignTokens(unittest.TestCase):
    def test_generated_tokens_are_current(self):
        self.assertEqual(TOKENS.main(["--check"]), 0)

    def test_text_tones_meet_wcag_aa_wherever_they_carry_content(self):
        blocks = TOKENS.blocks(TOKENS.CSS.read_text())
        backgrounds = ["card", "chrome", "subtle", "surface", "hover", "hover-card", "selected",
                       "recess", "warning-subtle"]
        pairs = list(product(["text", "text-muted", "text-faint"], backgrounds))
        pairs += list(product(["text-muted"], ["diff-add-strong", "diff-del-strong", "field"]))
        for tone in ["accent", "success", "warning", "danger"]:
            pairs += list(product([tone], ["card", "subtle", "surface", "hover", tone + "-subtle"]))
        pairs += [("on-accent", "accent"), ("on-key", "key"), ("tide", "card"), ("person", "card")]
        pairs += [("on-data", f"data-{lane}") for lane in (1, 2, 3)]
        pairs += [("syn-com", background) for background in ["diff-add", "diff-del", "recess"]]
        pairs += [("tag-text", f"tag-{index}") for index in range(10)]
        pairs += [("text", f"note-{name}") for name in ["yellow", "pink", "blue", "green", "purple"]]
        for theme in [".theme-light", ".theme-dark"]:
            tokens = blocks[theme]
            for tone, background in pairs:
                with self.subTest(theme=theme, tone=tone, background=background):
                    self.assertGreaterEqual(text_contrast(tokens, tone, background), 4.5)

    def test_liquid_sets_font_sizes_only_through_tokens(self):
        for path in (TOKENS.ROOT / "liquid/app/lib").rglob("*.dart"):
            self.assertNotRegex(path.read_text(), r"fontSize:\s*[\d.]+", path)
