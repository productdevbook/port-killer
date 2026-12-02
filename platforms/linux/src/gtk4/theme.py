"""
The v4 design tokens (light and dark) and the stylesheet built from them.
No GTK here: the window loads build_css(dark) into a CssProvider and swaps
it when libadwaita's color scheme changes.
"""
import os
import re
from string import Template

LIGHT = {
    "brand": "#FF6B6B", "on_brand": "#18181B",
    "ink": "#18181B", "ground": "#F7F7F5", "sidebar": "#EFEFEC", "sidebar_sel": "#E2E2DE",
    "surface": "#FFFFFF", "raised": "#F1F1EE", "border": "#E4E4E1", "divider": "#F3F3F0",
    "table_head": "#FAFAF8", "muted": "#52525B", "link": "#1D5FD1",
    "up": "#22C55E", "warn": "#F59E0B", "down": "#DC2626", "stopped": "#A1A1AA",
    "on_strong": "#FFFFFF",
    "local_fg": "#3F3F46",
    "public_bg": "#FDECEC", "public_fg": "#9F1F1F",
    "tailnet_bg": "#E8F0FD", "tailnet_fg": "#1D4ED8",
    "cluster_bg": "#F1ECFD", "cluster_fg": "#5B21B6",
    "destructive_bg": "#FDECEC", "destructive_fg": "#9F1F1F",
    "open_bg": "#E7F6EC", "open_fg": "#166534",
    "clash_bg": "#FEF3C7", "clash_fg": "#92400E",
}

DARK = {
    "brand": "#FF6B6B", "on_brand": "#18181B",
    "ink": "#F4F4F5", "ground": "#18181B", "sidebar": "#1F1F23", "sidebar_sel": "#2E2E33",
    "surface": "#202024", "raised": "#2A2A2E", "border": "#3A3A40", "divider": "rgba(255,255,255,0.05)",
    "table_head": "#202024", "muted": "#A1A1AA", "link": "#8AB8FF",
    "up": "#4ADE80", "warn": "#FBBF24", "down": "#FF9A9A", "stopped": "#A1A1AA",
    "on_strong": "#18181B",
    "local_fg": "#D4D4D8",
    "public_bg": "rgba(255,107,107,0.14)", "public_fg": "#FF9A9A",
    "tailnet_bg": "rgba(138,184,255,0.14)", "tailnet_fg": "#8AB8FF",
    "cluster_bg": "rgba(167,139,250,0.16)", "cluster_fg": "#C4B5FD",
    "destructive_bg": "rgba(255,107,107,0.16)", "destructive_fg": "#FF9A9A",
    "open_bg": "rgba(74,222,128,0.14)", "open_fg": "#4ADE80",
    "clash_bg": "rgba(251,191,36,0.14)", "clash_fg": "#FBBF24",
}

STYLE_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "style.css")


def build_css(dark, template=None):
    """The stylesheet with one palette substituted in"""
    if template is None:
        with open(STYLE_PATH, encoding="utf-8") as f:
            template = f.read()
    return Template(template).substitute(DARK if dark else LIGHT)


def tokens_used(template):
    return set(re.findall(r"\$(\w+)", template))
