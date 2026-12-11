#!/usr/bin/env python3
"""Checks that each theme's text colours meet WCAG AA (4.5:1) on the
backgrounds they are drawn on. Exits non-zero if any pair falls short."""
import re
import sys
from pathlib import Path

ASSETS = Path(__file__).resolve().parent.parent / "crates/mergeline-app/assets"
SYNTAX = ["--tk-comment", "--tk-string", "--tk-number", "--tk-const", "--tk-keyword", "--tk-fn", "--tk-type"]
PAIRS = [
    ("--ink", "--paper"), ("--ink", "--paper-raised"), ("--ink", "--paper-sunk"),
    ("--ink", "--add-bg"), ("--ink", "--del-bg"),
    ("--ink-soft", "--paper"), ("--ink-soft", "--paper-raised"), ("--ink-soft", "--paper-sunk"),
    ("--ink-faint", "--paper"), ("--ink-faint", "--paper-raised"), ("--ink-faint", "--paper-sunk"),
    ("--ink-faint", "--add-bg"), ("--ink-faint", "--del-bg"),
    ("--accent", "--paper"), ("--accent", "--paper-raised"), ("--accent", "--paper-sunk"),
    ("--accent", "--accent-soft"),
    ("--on-accent", "--accent-fill"), ("--on-accent", "--danger-fill"),
    ("--ink", "--pop"), ("--ink-soft", "--pop"), ("--ink", "--select"), ("--ink-soft", "--select"),
    ("--ink", "--hover"), ("--ink-soft", "--hover"), ("--accent", "--pop"),
    ("--approved", "--approved-soft"), ("--approved", "--paper"), ("--approved", "--paper-raised"),
    ("--del-mark", "--paper"), ("--del-mark", "--paper-raised"), ("--del-mark", "--paper-sunk"),
    ("--del-mark", "--del-bg"),
    ("--add-mark", "--paper"), ("--add-mark", "--paper-raised"), ("--add-mark", "--paper-sunk"),
    ("--add-mark", "--add-bg"),
] + [(token, bg) for token in SYNTAX for bg in ("--paper-raised", "--add-bg", "--del-bg")]


def tokens(text):
    return dict(re.findall(r"(--[\w-]+):\s*(#[0-9a-fA-F]{6});", text))


def luminance(colour):
    channels = [int(colour[i:i + 2], 16) / 255 for i in (1, 3, 5)]
    linear = [c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4 for c in channels]
    return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]


def ratio(a, b):
    high, low = sorted((luminance(a), luminance(b)), reverse=True)
    return (high + 0.05) / (low + 0.05)


theme = (ASSETS / "theme.css").read_text()
light = tokens(theme[: theme.index("* { box-sizing")])
themes = {"light": light, "dark": {**light, **tokens((ASSETS / "dark.css").read_text())}}
failed = False
for name, colours in themes.items():
    for text, background in PAIRS:
        value = ratio(colours[text], colours[background])
        if value < 4.5:
            failed = True
            print(f"{name}: {text} on {background} is {value:.2f}:1, under 4.5:1")
print("contrast: FAILED" if failed else f"contrast: OK ({len(PAIRS)} pairs in each of {len(themes)} themes)")
sys.exit(1 if failed else 0)
