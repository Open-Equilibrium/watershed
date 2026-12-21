from itertools import product
import tempfile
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
    def test_conversion_and_drift(self):
        self.assertEqual(TOKENS.main(["--check"]), 0)
        sample = """:root { --ws-font-ui: "Noto's, Sans", A$B, "X/*Y*/"; /* --ws-a: 7px; } */ --ws-a: 14px }
        .theme-light { --ws-opacity: 130%; --ws-shadow: 0 0 0 1px rgba(15, 15, 15, 0.05); }
        .theme-dark { --ws-opacity: 12px; --ws-shadow: 0 3px 6px rgba(0, 0, 0, 0.3); }"""
        dart = TOKENS.render(sample)
        for part in [r"['Noto\'s, Sans', 'A\$B', 'X/*Y*/']", "a = 14;", "opacity: 1.3,", "opacity: 12,",
                     "spreadRadius: 1,", "Color(0x0D0F0F0F)", "Color(0x4D000000)"]:
            self.assertIn(part, dart)
        self.assertEqual(TOKENS.render(sample + "/* :root {}"), dart)
        for old, new in [("14px", "1em"), ("12px", "#123456"), ("15,", "256,"), ("0.3", "1.1"),
                         ('Sans"', 'Sans'), (".theme-light", ".other"), (".theme-dark", ":root")]:
            with self.assertRaises(ValueError, msg=new):
                TOKENS.render(sample.replace(old, new))
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        args = ["--css", str(folder / "tokens.css"), "--dart", str(folder / "tokens.dart")]
        Path(args[1]).write_text(sample)
        self.assertEqual(TOKENS.main(args), 0)
        Path(args[1]).write_text(sample.replace("14px", "15px"))
        self.assertEqual(TOKENS.main([*args, "--check"]), 1)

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
