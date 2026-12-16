#!/usr/bin/env python3
"""Generate the README badges and benchmark charts as local SVG files (no badge
services, no network). Numbers come from the measurements described in the README
"Benchmarks" section; update them here and re-run:

    python3 -I tools/readme/make_assets.py
"""
from pathlib import Path

OUT = Path(__file__).resolve().parents[2] / "docs" / "images"
FONT = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif"

# ---------------------------------------------------------------- badges

BADGES = [
    ("status", "status", "beta", "#d9731e"),
    ("macos", "platform", "macOS 14+", "#3d4a5c"),
    ("rust", "core", "Rust", "#b7410e"),
    ("tauri", "shell", "Tauri 2", "#1f8f9e"),
    ("svelte", "ui", "Svelte 5", "#e2512a"),
    ("size", "app size", "5.6 MB", "#2a9d8f"),
    ("telemetry", "telemetry", "none", "#2f8f4e"),
    ("license", "license", "MIT", "#6a5acd"),
]


def text_width(s: str) -> float:
    # rough width of 11px sans-serif text
    narrow = set("iljtf.,:;|!' ")
    wide = set("mwMW@")
    return sum(3.6 if c in narrow else 9.0 if c in wide else 6.6 for c in s)


def badge(label: str, value: str, color: str) -> str:
    lw, vw = text_width(label) + 16, text_width(value) + 16
    w = lw + vw
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="{w:.0f}" height="22" role="img" aria-label="{label}: {value}">
  <linearGradient id="s" x2="0" y2="100%"><stop offset="0" stop-color="#fff" stop-opacity=".18"/><stop offset="1" stop-opacity=".12"/></linearGradient>
  <clipPath id="r"><rect width="{w:.0f}" height="22" rx="6"/></clipPath>
  <g clip-path="url(#r)">
    <rect width="{lw:.0f}" height="22" fill="#2b2f36"/>
    <rect x="{lw:.0f}" width="{vw:.0f}" height="22" fill="{color}"/>
    <rect width="{w:.0f}" height="22" fill="url(#s)"/>
  </g>
  <g fill="#fff" font-family="{FONT}" font-size="11" font-weight="600">
    <text x="{lw / 2:.1f}" y="15" text-anchor="middle" fill-opacity=".85">{label}</text>
    <text x="{lw + vw / 2:.1f}" y="15" text-anchor="middle">{value}</text>
  </g>
</svg>
'''


# ---------------------------------------------------------------- charts

APPS = [
    # name, size on disk (MB), memory with a repo open (MB), colour
    ("GitKraken 12.8", 665, 747, "#8e7cc3"),
    ("GitHub Desktop 3.4", 398, 595, "#8a94a6"),
    ("GitOcean 0.1", 5.6, 151, "url(#ocean)"),
]


def chart(title: str, subtitle: str, idx: int, unit: str, y0: int) -> str:
    left, width, bar_h, gap = 190, 470, 26, 14
    peak = max(a[idx] for a in APPS)
    rows = []
    for i, app in enumerate(APPS):
        name, value = app[0], app[idx]
        y = y0 + 52 + i * (bar_h + gap)
        w = max(4.0, width * value / peak)
        label = f"{value:g} {unit}"
        mine = "GitOcean" in name
        rows.append(f'''
    <text class="name{' mine' if mine else ''}" x="{left - 14}" y="{y + 18}" text-anchor="end">{name}</text>
    <rect x="{left}" y="{y}" width="{w:.1f}" height="{bar_h}" rx="7" fill="{app[3]}"/>
    <text class="value{' mine' if mine else ''}" x="{left + w + 10:.1f}" y="{y + 18}">{label}</text>''')
    return f'''
  <g>
    <text class="title" x="24" y="{y0 + 22}">{title}</text>
    <text class="sub" x="24" y="{y0 + 40}">{subtitle}</text>{''.join(rows)}
  </g>'''


def charts() -> str:
    h = 2 * 190 + 10
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="760" height="{h}" viewBox="0 0 760 {h}" role="img"
  aria-label="Benchmarks: size on disk and memory use of GitKraken, GitHub Desktop and GitOcean">
  <style>
    .card {{ fill: #fbf7ef; stroke: #e6dccb; }}
    .title {{ font: 700 17px {FONT}; fill: #2b2a26; }}
    .sub {{ font: 400 12px {FONT}; fill: #7a7468; }}
    .name {{ font: 500 13px {FONT}; fill: #4a463e; }}
    .value {{ font: 600 13px {FONT}; fill: #4a463e; }}
    .mine {{ fill: #1b7f86; font-weight: 700; }}
    @media (prefers-color-scheme: dark) {{
      .card {{ fill: #0f1a2b; stroke: #22324a; }}
      .title {{ fill: #e8eef7; }}
      .sub {{ fill: #8fa0b8; }}
      .name, .value {{ fill: #c9d4e5; }}
      .mine {{ fill: #5fd7e6; }}
    }}
  </style>
  <defs>
    <linearGradient id="ocean" x1="0" x2="1"><stop offset="0" stop-color="#1f8f9e"/><stop offset="1" stop-color="#5fd7e6"/></linearGradient>
  </defs>
  <rect class="card" x="1" y="1" width="758" height="{h - 2}" rx="16"/>{chart("Size on disk", "The .app bundle, measured with du — smaller is better", 1, "MB", 10)}{chart("Memory with a repository open", "Physical footprint of every process of the app (macOS footprint) — smaller is better", 2, "MB", 200)}
</svg>
'''


def main() -> None:
    (OUT / "badges").mkdir(parents=True, exist_ok=True)
    for name, label, value, color in BADGES:
        (OUT / "badges" / f"{name}.svg").write_text(badge(label, value, color))
    (OUT / "benchmarks.svg").write_text(charts())
    print(f"wrote {len(BADGES)} badges and benchmarks.svg to {OUT}")


if __name__ == "__main__":
    main()
