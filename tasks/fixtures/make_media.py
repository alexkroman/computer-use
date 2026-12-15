"""Builds the binary fixtures for the Impress, GIMP and VLC tasks:
deck.odp, photo.png, clip.mp4. Needs python-pptx, soffice, ImageMagick, ffmpeg.
Run from this directory: python3 -P make_media.py (-P: inspect.py here must not shadow the standard module)"""

import subprocess

from pptx import Presentation

SLIDES = [
    ("Northwind Q3 Review", ["Prepared by the operations team"]),
    ("Highlights", ["Revenue up 12 percent", "Two new regional offices", "Support backlog cleared"]),
    ("Risks", ["Supplier delays in the north", "Hiring behind plan"]),
    ("Budget", ["Travel: 18,000", "Equipment: 42,500", "Training: 9,200"]),
    ("Timeline", ["October: pilot", "November: rollout", "December: review"]),
]
deck = Presentation()
for index, (title, lines) in enumerate(SLIDES):
    slide = deck.slides.add_slide(deck.slide_layouts[0 if index == 0 else 1])
    slide.shapes.title.text = title
    body = slide.placeholders[1].text_frame
    body.text = lines[0]
    for line in lines[1:]:
        body.add_paragraph().text = line
deck.save("deck.pptx")
subprocess.run(["soffice", "--headless", "--convert-to", "odp", "deck.pptx"], check=True)
subprocess.run(["unlink", "deck.pptx"], check=True)
# Left half red, right half blue, with a white disc: flips and rotations are easy to tell apart.
subprocess.run(
    [
        "convert",
        "-size",
        "300x400",
        "xc:#cc2222",
        "xc:#2244cc",
        "+append",
        "-fill",
        "white",
        "-draw",
        "circle 150,120 150,170",
        "photo.png",
    ],
    check=True,
)
subprocess.run(
    [
        "ffmpeg",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc=duration=37:size=640x360:rate=12",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=37",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-crf",
        "32",
        "-c:a",
        "aac",
        "-b:a",
        "32k",
        "-shortest",
        "clip.mp4",
    ],
    check=True,
)
