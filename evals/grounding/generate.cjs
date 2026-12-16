#!/usr/bin/env node
// Generates this repository's own click-accuracy set.
//
// Each scene is a mock desktop application drawn as a web page and rendered
// by headless Chromium, so the box a correct click must land in comes
// straight from the page's layout: exact, with no labelling step. The mix of
// screen sizes, target sizes, element types and instruction styles follows
// the public grounding benchmarks as measured in evals/reference/profile.json
// (OSWorld-G for the "std" slice, ScreenSpot-Pro for "hidpi", ScreenSpot-v2
// for "easy"); none of their screenshots or instructions are used.
//
//   node evals/grounding/generate.cjs [--scenes 60] [--seed 7]
//
// Writes evals/grounding/own.jsonl and the screenshots under
// evals/grounding/data/own/. The same seed gives the same scenes.

const fs = require("fs");
const path = require("path");
const { chromium } = require("playwright");

const HERE = __dirname;
const ICON_DIR = path.join(HERE, "node_modules/lucide-static/icons");

// ---------------------------------------------------------------- randomness

function rngFrom(seed) {
  let a = seed >>> 0;
  const next = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const r = {
    next,
    int: (lo, hi) => lo + Math.floor(next() * (hi - lo + 1)),
    pick: (list) => list[Math.floor(next() * list.length)],
    chance: (p) => next() < p,
    shuffle: (list) => {
      const out = list.slice();
      for (let i = out.length - 1; i > 0; i--) {
        const j = Math.floor(next() * (i + 1));
        [out[i], out[j]] = [out[j], out[i]];
      }
      return out;
    },
    sample: (list, n) => r.shuffle(list).slice(0, n),
  };
  return r;
}

// ------------------------------------------------------------------- icons
// name in the icon set → [what it looks like, what it does]. An instruction
// uses one or the other, as the public sets do ("the funnel icon" / "open
// the filter").

const ICONS = {
  scissors: ["the scissors icon", "Cut the selection"],
  copy: ["the icon of two overlapping sheets", "Copy the selection"],
  "clipboard-paste": ["the clipboard icon", "Paste from the clipboard"],
  save: ["the floppy disk icon", "Save the file"],
  "undo-2": ["the arrow curving back to the left", "Undo the last action"],
  "redo-2": ["the arrow curving forward to the right", "Redo the last undone action"],
  bold: ["the bold 'B' icon", "Make the text bold"],
  italic: ["the slanted 'I' icon", "Make the text italic"],
  underline: ["the underlined 'U' icon", "Underline the text"],
  strikethrough: ["the struck-through 'S' icon", "Strike through the text"],
  "align-left": ["the left-aligned lines icon", "Align the text to the left"],
  "align-center": ["the centered lines icon", "Center the text"],
  "align-right": ["the right-aligned lines icon", "Align the text to the right"],
  "align-justify": ["the icon of four equal-width lines", "Justify the text"],
  list: ["the bulleted list icon", "Start a bulleted list"],
  "list-ordered": ["the numbered list icon", "Start a numbered list"],
  link: ["the chain link icon", "Insert a hyperlink"],
  image: ["the picture icon", "Insert an image"],
  table: ["the table grid icon", "Insert a table"],
  printer: ["the printer icon", "Print the document"],
  search: ["the magnifying glass icon", "Search"],
  "zoom-in": ["the magnifying glass with a plus", "Zoom in"],
  "zoom-out": ["the magnifying glass with a minus", "Zoom out"],
  settings: ["the gear icon", "Open the settings"],
  "trash-2": ["the trash can icon", "Delete the selected item"],
  folder: ["the folder icon", "Open a folder"],
  "file-plus": ["the page icon with a plus", "Create a new file"],
  download: ["the downward arrow into a tray", "Download"],
  upload: ["the upward arrow out of a tray", "Upload a file"],
  "share-2": ["the three connected dots icon", "Share"],
  lock: ["the closed padlock icon", "Lock"],
  eye: ["the eye icon", "Show the preview"],
  pencil: ["the pencil icon", "Use the pencil tool"],
  eraser: ["the eraser icon", "Use the eraser tool"],
  paintbrush: ["the paintbrush icon", "Use the paintbrush tool"],
  pipette: ["the eyedropper icon", "Pick a color from the image"],
  crop: ["the crop icon of two overlapping corners", "Crop the image"],
  move: ["the four-way arrow icon", "Use the move tool"],
  "rotate-cw": ["the clockwise circular arrow", "Rotate clockwise"],
  "rotate-ccw": ["the counter-clockwise circular arrow", "Rotate counter-clockwise"],
  "flip-horizontal": ["the icon of two mirrored triangles side by side", "Flip horizontally"],
  layers: ["the icon of stacked sheets", "Show the layers"],
  type: ["the capital 'T' icon", "Use the text tool"],
  "pen-tool": ["the fountain pen nib icon", "Use the pen (paths) tool"],
  hand: ["the open hand icon", "Pan the canvas"],
  "mouse-pointer": ["the arrow cursor icon", "Use the selection tool"],
  "wand-sparkles": ["the magic wand icon", "Select by color with the magic wand"],
  "paint-bucket": ["the paint bucket icon", "Fill an area with color"],
  play: ["the triangular play icon", "Start playback"],
  pause: ["the two vertical bars icon", "Pause playback"],
  "skip-forward": ["the skip-to-next icon", "Skip to the next track"],
  "skip-back": ["the skip-to-previous icon", "Go back to the previous track"],
  "volume-2": ["the loudspeaker icon", "Change the volume"],
  "volume-x": ["the loudspeaker with a cross", "Mute the sound"],
  mic: ["the microphone icon", "Record audio"],
  camera: ["the camera icon", "Take a screenshot"],
  bell: ["the bell icon", "Show notifications"],
  star: ["the star icon", "Add to favorites"],
  bookmark: ["the bookmark ribbon icon", "Bookmark this"],
  flag: ["the flag icon", "Flag this item"],
  tag: ["the price-tag icon", "Add a tag"],
  funnel: ["the funnel icon", "Filter the list"],
  "sliders-horizontal": ["the icon of horizontal sliders", "Adjust the options"],
  "refresh-cw": ["the two circling arrows icon", "Refresh"],
  house: ["the house icon", "Go to the home location"],
  mail: ["the envelope icon", "Open the mail"],
  send: ["the paper plane icon", "Send the message"],
  reply: ["the single arrow bending left", "Reply to the sender"],
  "reply-all": ["the double arrow bending left", "Reply to everyone"],
  forward: ["the arrow bending right", "Forward the message"],
  archive: ["the storage box icon", "Archive the message"],
  calendar: ["the calendar icon", "Open the calendar"],
  clock: ["the clock icon", "Show the history"],
  user: ["the person silhouette icon", "Open the account menu"],
  bug: ["the bug icon", "Start debugging"],
  terminal: ["the terminal prompt icon", "Open a terminal"],
  "git-branch": ["the branching lines icon", "Open source control"],
  blocks: ["the building blocks icon", "Open the extensions"],
  database: ["the cylinder icon", "Open the database view"],
  "chart-column": ["the bar chart icon", "Insert a chart"],
  "chart-pie": ["the pie chart icon", "Insert a pie chart"],
  sigma: ["the Greek sigma (Σ) icon", "Sum the selected cells"],
  percent: ["the percent sign icon", "Format as a percentage"],
  "dollar-sign": ["the dollar sign icon", "Format as currency"],
  "arrow-down-a-z": ["the 'A to Z' icon with a downward arrow", "Sort ascending"],
  "arrow-up-z-a": ["the 'Z to A' icon with an upward arrow", "Sort descending"],
  "wrap-text": ["the icon of a line wrapping back", "Wrap the text"],
  highlighter: ["the highlighter pen icon", "Highlight the text"],
  superscript: ["the 'x' with a small raised 2", "Format as superscript"],
  subscript: ["the 'x' with a small lowered 2", "Format as subscript"],
  quote: ["the quotation marks icon", "Insert a block quote"],
  "spell-check": ["the 'A' with a check mark", "Check the spelling"],
  "circle-help": ["the question mark in a circle", "Open the help"],
  info: ["the letter 'i' in a circle", "Show information"],
  ruler: ["the ruler icon", "Use the measure tool"],
  "grid-3x3": ["the three-by-three grid icon", "Toggle the grid"],
  magnet: ["the horseshoe magnet icon", "Toggle snapping"],
  paperclip: ["the paperclip icon", "Attach a file"],
  palette: ["the painter's palette icon", "Open the color palette"],
  pin: ["the pushpin icon", "Pin this item"],
  maximize: ["the icon of four outward corners", "Enter full screen"],
  "columns-2": ["the two-column layout icon", "Split the view in two"],
  "panel-left": ["the icon of a window with a left sidebar", "Toggle the sidebar"],
  history: ["the clock with a circular arrow", "Open the version history"],
  keyboard: ["the keyboard icon", "Show the keyboard shortcuts"],
  globe: ["the globe icon", "Change the language"],
  moon: ["the crescent moon icon", "Switch to dark mode"],
  "cloud-upload": ["the cloud with an upward arrow", "Sync to the cloud"],
  "shopping-cart": ["the shopping cart icon", "Open the shopping cart"],
  heart: ["the heart icon", "Add to the wishlist"],
};

const iconCache = {};
function iconSvg(name) {
  if (!(name in iconCache)) {
    const file = path.join(ICON_DIR, `${name}.svg`);
    iconCache[name] = fs.existsSync(file)
      ? fs
          .readFileSync(file, "utf8")
          .replace(/<!--[\s\S]*?-->/g, "")
          .replace(/\s+/g, " ")
          .replace(/ class="[^"]*"/, "")
      : null;
  }
  return iconCache[name];
}
const ICON_NAMES = Object.keys(ICONS).filter((name) => {
  if (!iconSvg(name)) console.error(`icon set has no "${name}"; skipped`);
  return iconSvg(name);
});

// ------------------------------------------------------------------- words

const W = {
  people: [
    "Okafor",
    "Lindqvist",
    "Marchetti",
    "Yamada",
    "Castellanos",
    "Novak",
    "Adeyemi",
    "Thorsen",
    "Kowalczyk",
    "Haddad",
    "Petrov",
    "Nakamura",
    "Bergstrom",
    "Oyelaran",
    "Fitzgerald",
    "Varga",
    "Quispe",
    "Halloran",
    "Iwasaki",
    "Dlamini",
  ],
  first: [
    "Priya",
    "Tomás",
    "Ingrid",
    "Kwame",
    "Mei",
    "Lukas",
    "Amara",
    "Søren",
    "Farah",
    "Diego",
    "Hana",
    "Olu",
    "Greta",
    "Rafael",
    "Yuki",
    "Nadia",
  ],
  files: [
    "utils.py",
    "main.rs",
    "config.yaml",
    "README.md",
    "server.ts",
    "schema.sql",
    "parser.go",
    "index.html",
    "styles.css",
    "Makefile",
    "routes.py",
    "models.py",
    "test_api.py",
    "deploy.sh",
    "notes.txt",
    "client.js",
    "types.d.ts",
    "Cargo.toml",
    "handler.rb",
    "report.tex",
    "build.gradle",
    "docker-compose.yml",
    "settings.json",
    "worker.py",
    "cache.rs",
    "auth.ts",
  ],
  docs: [
    "Q3 forecast.xlsx",
    "Offsite agenda.docx",
    "Budget draft.ods",
    "Roadmap 2025.pptx",
    "Invoice 1042.pdf",
    "Meeting notes.txt",
    "Hiring plan.docx",
    "Logo final.png",
    "Site survey.pdf",
    "Travel receipts.zip",
    "Onboarding.odp",
    "Team photo.jpg",
    "Contract v2.docx",
    "Sales by region.csv",
    "Floor plan.svg",
    "Press release.odt",
    "Interview.mp3",
    "Demo recording.mp4",
  ],
  folders: [
    "Documents",
    "Downloads",
    "Pictures",
    "Music",
    "Videos",
    "Desktop",
    "Projects",
    "Archive",
    "Shared",
    "Templates",
    "Backups",
    "Screenshots",
  ],
  menus: ["File", "Edit", "View", "Insert", "Format", "Tools", "Window", "Help"],
  sheetMenus: [
    "File",
    "Edit",
    "View",
    "Insert",
    "Format",
    "Styles",
    "Sheet",
    "Data",
    "Tools",
    "Window",
    "Help",
  ],
  imageMenus: [
    "File",
    "Edit",
    "Select",
    "View",
    "Image",
    "Layer",
    "Colors",
    "Tools",
    "Filters",
    "Windows",
    "Help",
  ],
  products: [
    "Keyboards",
    "Monitors",
    "Cables",
    "Docks",
    "Webcams",
    "Headsets",
    "Routers",
    "Tablets",
    "Chargers",
    "Speakers",
    "Stylus",
    "Adapters",
    "Projectors",
    "Scanners",
  ],
  layers: [
    "Background",
    "Sky",
    "Mountains",
    "Foreground trees",
    "Title text",
    "Logo",
    "Shadow",
    "Highlights",
    "Color grade",
    "Vignette",
    "Sketch",
    "Border",
  ],
  settings: [
    "Night Light",
    "Automatic updates",
    "Show hidden files",
    "Location services",
    "Bluetooth",
    "Do Not Disturb",
    "Screen reader",
    "Tap to click",
    "Natural scrolling",
    "Auto-save",
    "Spell checking",
    "Send crash reports",
    "Remember open windows",
    "Show battery percentage",
    "Large text",
    "Reduce motion",
    "Sticky keys",
    "Sync bookmarks",
  ],
  dropdowns: [
    ["Language", ["English (US)", "Deutsch", "Español", "日本語"]],
    ["Theme", ["System", "Light", "Dark"]],
    ["Default browser", ["Firefox", "Chromium", "Epiphany"]],
    ["Time zone", ["UTC", "Europe/Oslo", "Asia/Tokyo"]],
    ["Font", ["Inter", "DejaVu Sans", "Carlito"]],
    ["Refresh rate", ["60 Hz", "75 Hz", "120 Hz"]],
    ["Units", ["Metric", "Imperial"]],
    ["Startup page", ["Blank", "Last session", "Home"]],
  ],
  sliders: [
    "Volume",
    "Brightness",
    "Pointer speed",
    "Opacity",
    "Zoom",
    "Key repeat delay",
    "Contrast",
    "Balance",
    "Hardness",
    "Spacing",
  ],
  steppers: [
    "Font size",
    "Tab width",
    "Grid spacing",
    "Undo levels",
    "Margin",
    "Line height",
    "Columns",
    "Timeout",
  ],
  categories: [
    "General",
    "Appearance",
    "Network",
    "Sound",
    "Displays",
    "Keyboard",
    "Mouse & Touchpad",
    "Privacy",
    "Accounts",
    "Notifications",
    "Power",
    "Accessibility",
    "Date & Time",
    "Sharing",
    "Printers",
    "About",
  ],
  subjects: [
    "Q3 planning sync",
    "Invoice 1042 overdue",
    "Re: offsite logistics",
    "Your receipt from Northwind",
    "Draft press release",
    "Welcome to the team",
    "Server maintenance window",
    "Lunch on Thursday?",
    "Updated floor plan",
    "Action required: timesheet",
    "Photos from the launch",
    "Contract renewal terms",
    "Re: Re: budget numbers",
    "Conference travel",
    "New comment on your review",
    "Security alert",
    "Weekly digest",
    "Interview schedule",
  ],
  mailFolders: [
    "Inbox",
    "Starred",
    "Drafts",
    "Sent",
    "Archive",
    "Spam",
    "Trash",
    "Receipts",
    "Travel",
    "Newsletters",
  ],
  ribbonTabs: ["Home", "Insert", "Layout", "References", "Review", "View"],
  panelTabs: ["Problems", "Output", "Debug Console", "Terminal", "Ports"],
  cadToggles: ["SNAP", "GRID", "ORTHO", "POLAR", "OSNAP", "OTRACK", "DYN", "LWT"],
  cadTools: [
    "Line",
    "Polyline",
    "Circle",
    "Arc",
    "Rectangle",
    "Hatch",
    "Trim",
    "Extend",
    "Fillet",
    "Chamfer",
    "Mirror",
    "Offset",
    "Array",
    "Scale",
    "Stretch",
    "Dimension",
    "Leader",
    "Extrude",
    "Revolve",
    "Sweep",
    "Loft",
    "Shell",
  ],
  cadProps: [
    ["Layer", "0-WALLS"],
    ["Color", "ByLayer"],
    ["Linetype", "Continuous"],
    ["Lineweight", "0.25 mm"],
    ["Length", "4820.00"],
    ["Angle", "90.0°"],
    ["Thickness", "0.00"],
    ["Material", "Concrete"],
    ["Elevation", "2700.00"],
    ["Scale", "1:50"],
  ],
  shop: [
    "Trail Runner Pro",
    "Summit Tent 2P",
    "Ridge Stove",
    "Canyon Bottle",
    "Alpine Lantern",
    "Drift Hammock",
    "Mesa Cap",
    "Granite Pack 40L",
    "Fjord Jacket",
    "Dune Sandals",
    "Polar Flask",
    "Cinder Gloves",
  ],
  nav: ["Home", "Products", "Pricing", "Docs", "Blog", "Support", "Careers", "Contact"],
  prose: [
    "The committee reviewed the proposal on Tuesday and agreed that the revised timeline was realistic given the current staffing.",
    "Each regional office will submit its figures before the quarter closes so that the summary can be prepared without delay.",
    "Travel requests must include an estimate of costs along with a short note explaining why the trip cannot be handled remotely.",
    "After the pilot ended the team gathered feedback from eleven customers and grouped the comments into four broad themes.",
    "Maintenance is scheduled for Saturday night because traffic is lowest then and a rollback would affect the fewest people.",
    "The new template keeps headings short uses plain language throughout and places every table directly after its first mention.",
  ],
  code: [
    "def load_config(path):",
    "    with open(path) as handle:",
    "        data = yaml.safe_load(handle)",
    "    return Settings(**data)",
    "",
    "class Worker(Thread):",
    "    def __init__(self, queue, retries=3):",
    "        super().__init__(daemon=True)",
    "        self.queue = queue",
    "        self.retries = retries",
    "",
    "    def run(self):",
    "        while True:",
    "            job = self.queue.get()",
    "            try:",
    "                job.execute()",
    "            except TransientError:",
    "                self.requeue(job)",
    "            finally:",
    "                self.queue.task_done()",
    "",
    "def main(argv=None):",
    "    args = parse_args(argv)",
    "    settings = load_config(args.config)",
    "    pool = [Worker(queue) for _ in range(settings.workers)]",
    "    for worker in pool:",
    "        worker.start()",
    "    queue.join()",
    "    return 0",
  ],
};

const esc = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;");
const ordinal = (n) =>
  ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth"][n - 1] || `${n}th`;

// ------------------------------------------------------------- scene context

function makeContext(rng) {
  const ctx = {
    rng,
    targets: [],
    absent: [],
    usedIcons: new Set(),
    // Marks an element as something an instruction can point at.
    mark(category, instruction, fine) {
      ctx.targets.push({ category, instruction, fine: fine || null });
      return ` data-g="${ctx.targets.length - 1}"`;
    },
    // An icon button; each icon appears once per scene so that "the gear
    // icon" has one answer. `where` names the bar for the instruction.
    iconButton(name, where, extraClass = "") {
      ctx.usedIcons.add(name);
      const [looks, does] = ICONS[name];
      const instruction = rng.chance(0.5)
        ? `${does}${where && rng.chance(0.35) ? ` using ${where}` : ""}`
        : `Click ${looks}${where ? ` in ${where}` : ""}`;
      return `<button class="ib ${extraClass}"${ctx.mark("element_recognition", instruction)} title="">${iconSvg(name)}</button>`;
    },
    freshIcons(n) {
      const pool = rng.shuffle(ICON_NAMES.filter((name) => !ctx.usedIcons.has(name))).slice(0, n);
      pool.forEach((name) => ctx.usedIcons.add(name));
      return pool;
    },
    plainIcon: (name) => iconSvg(name) || "",
  };
  return ctx;
}

// A slider whose track is the target for "set X to N%".
function slider(ctx, label, where) {
  const value = ctx.rng.int(5, 95);
  let goal = ctx.rng.pick([10, 20, 25, 30, 40, 50, 60, 70, 75, 80, 90]);
  if (Math.abs(goal - value) < 8) goal = goal > 50 ? goal - 30 : goal + 30;
  const instruction = ctx.rng.pick([
    `Click the ${goal}% position of the ${label} slider${where}`,
    `Set the ${label} slider${where} to ${goal}% with one click on its track`,
  ]);
  return `<span class="slider"${ctx.mark("fine_grained_manipulation", instruction, { type: "slider", p: goal / 100 })}><span class="track"></span><span class="fill" style="width:${value}%"></span><span class="thumb" style="left:${value}%"></span></span>`;
}

function stepper(ctx, label, where) {
  const value = ctx.rng.int(2, 48);
  const up = ctx.rng.chance(0.5);
  const arrows = `<span class="arrows"><span class="arr"${up ? ctx.mark("fine_grained_manipulation", `Increase the ${label} value${where} by one step using its arrow`) : ""}>▲</span><span class="arr"${up ? "" : ctx.mark("fine_grained_manipulation", `Decrease the ${label} value${where} by one step using its arrow`)}>▼</span></span>`;
  return `<span class="stepper"><span class="num">${value}</span>${arrows}</span>`;
}

function windowChrome(ctx, title, style) {
  const m = (what) =>
    ctx.mark("layout_understanding", `${what} this window using its title bar button`);
  if (style === "mac") {
    return `<div class="titlebar mac"><span class="lights"><i class="l r"${m("Close")}></i><i class="l y"${m("Minimize")}></i><i class="l g"${m("Maximize")}></i></span><span class="tt">${esc(title)}</span></div>`;
  }
  const glyph =
    style === "win" ? ["&#x2212;", "&#x25A1;", "&#x2715;"] : ["&#x2212;", "&#x25A1;", "&#x2715;"];
  return `<div class="titlebar ${style}"><span class="tt">${esc(title)}</span><span class="wc"><b${m("Minimize")}>${glyph[0]}</b><b${m("Maximize")}>${glyph[1]}</b><b${m("Close")}>${glyph[2]}</b></span></div>`;
}

function menuBar(ctx, names) {
  return `<div class="menubar">${names.map((n) => `<span class="mi"${ctx.mark("text_matching", ctx.rng.pick([`Open the ${n} menu`, `Click "${n}" in the menu bar`]))}>${n}</span>`).join("")}</div>`;
}

// ----------------------------------------------------------------- templates

function ide(ctx) {
  const { rng } = ctx;
  const files = rng.sample(W.files, rng.int(10, 16));
  const open = rng.sample(files, rng.int(3, 5));
  const activity = ["search", "git-branch", "bug", "blocks", "database"].filter((n) =>
    ICON_NAMES.includes(n),
  );
  const tree = files
    .map(
      (f) =>
        `<div class="row"${ctx.mark("text_matching", rng.pick([`Open ${f} from the explorer`, `Click ${f} in the file tree`]))}><span class="fi">${ctx.plainIcon("file-text")}</span>${f}</div>`,
    )
    .join("");
  const tabs = open
    .map(
      (f, i) =>
        `<div class="tab ${i === 0 ? "on" : ""}"><span${ctx.mark("text_matching", `Switch to the ${f} editor tab`)}>${f}</span><span class="x"${ctx.mark("layout_understanding", `Close the editor tab for ${f}`)}>&#x2715;</span></div>`,
    )
    .join("");
  const start = rng.int(1, 180);
  const lineTarget = start + rng.int(3, W.code.length - 3);
  const code = W.code
    .map(
      (line, i) =>
        `<div class="cl"><span class="ln"${start + i === lineTarget ? ctx.mark("fine_grained_manipulation", `Click line number ${lineTarget} in the editor gutter`) : ""}>${start + i}</span><span class="src">${esc(line) || "&nbsp;"}</span></div>`,
    )
    .join("");
  const panel = rng.sample(W.panelTabs, 4);
  const nth = rng.int(1, 4);
  const panelTabs = panel
    .map(
      (p, i) =>
        `<span class="pt ${i === 1 ? "on" : ""}"${i + 1 === nth ? ctx.mark("layout_understanding", `Click the ${ordinal(nth)} tab of the bottom panel`) : ctx.mark("text_matching", `Show the ${p} panel`)}>${p}</span>`,
    )
    .join("");
  const branch = rng.pick(["main", "release/2.4", "fix/login-timeout", "feature/export"]);
  ctx.absent.push(`Open ${rng.pick(W.files.filter((f) => !files.includes(f)))} from the explorer`);
  return `
  ${menuBar(ctx, [...W.menus.slice(0, 3), "Selection", "Go", "Run", "Terminal", "Help"])}
  <div class="body row-flex grow">
    <div class="activity">${activity.map((n) => ctx.iconButton(n, "the activity bar")).join("")}<span class="grow"></span>${ctx.iconButton("user", "the activity bar")}${ctx.iconButton("settings", "the activity bar")}</div>
    <div class="side" style="width:15%"><div class="hd">EXPLORER<span class="grow"></span>${ctx.iconButton("file-plus", "the explorer header", "sm")}${ctx.iconButton("refresh-cw", "the explorer header", "sm")}</div>${tree}</div>
    <div class="grow col-flex">
      <div class="tabs">${tabs}<span class="grow"></span>${ctx.iconButton("columns-2", "the editor tab bar", "sm")}</div>
      <div class="code grow">${code}</div>
      <div class="panel"><div class="ptabs">${panelTabs}<span class="grow"></span>${ctx.iconButton("trash-2", "the bottom panel", "sm")}${ctx.iconButton("maximize", "the bottom panel", "sm")}</div><div class="term">$ pytest -q<br>...........F....<br>1 failed, 15 passed in 2.31s</div></div>
    </div>
  </div>
  <div class="status"><span${ctx.mark("text_matching", "Click the branch name in the status bar")}>${ctx.plainIcon("git-branch")} ${branch}</span><span class="grow"></span><span${ctx.mark("text_matching", "Click the cursor position indicator in the status bar")}>Ln ${lineTarget}, Col ${rng.int(1, 40)}</span><span${ctx.mark("text_matching", "Change the file encoding from the status bar")}>UTF-8</span><span${ctx.mark("text_matching", "Click the language mode in the status bar")}>Python</span>${ctx.iconButton("bell", "the status bar", "sm")}</div>`;
}

function sheet(ctx) {
  const { rng } = ctx;
  const cols = "ABCDEFGHIJKLMNOPQRSTUVWX".split("").slice(0, rng.int(12, 20));
  const rows = rng.int(22, 34);
  const names = rng.sample([...W.people, ...W.products], Math.min(rows - 2, 18));
  const tools = ctx.freshIcons(0);
  const bar1 = [
    "save",
    "printer",
    "scissors",
    "copy",
    "clipboard-paste",
    "undo-2",
    "redo-2",
    "search",
    "spell-check",
    "table",
    "image",
    "chart-column",
    "link",
  ].filter((n) => ICON_NAMES.includes(n));
  const bar2 = [
    "bold",
    "italic",
    "underline",
    "align-left",
    "align-center",
    "align-right",
    "wrap-text",
    "dollar-sign",
    "percent",
    "sigma",
    "arrow-down-a-z",
    "arrow-up-z-a",
    "funnel",
  ].filter((n) => ICON_NAMES.includes(n));
  const targetCell = `${rng.pick(cols.slice(2))}${rng.int(4, rows - 2)}`;
  const borderAt = rng.int(1, cols.length - 2);
  const colPick = rng.pick(cols);
  const rowPick = rng.int(2, rows - 1);
  const head = `<tr><th class="corner"></th>${cols.map((c, i) => `<th${c === colPick ? ctx.mark("layout_understanding", `Select the whole of column ${c} by its header`) : ""}>${c}${i === borderAt ? `<i class="edge"${ctx.mark("fine_grained_manipulation", `Click the border between the headers of columns ${c} and ${cols[i + 1]}`, { type: "self" })}></i>` : ""}</th>`).join("")}</tr>`;
  let body = "";
  for (let r = 1; r <= rows; r++) {
    body += `<tr><th${r === rowPick ? ctx.mark("layout_understanding", `Select row ${r} by its row header`) : ""}>${r}</th>`;
    for (const c of cols) {
      const address = `${c}${r}`;
      let text = "";
      let mark = "";
      if (c === "A" && r > 1 && r - 2 < names.length) {
        text = names[r - 2];
        if (rng.chance(0.4))
          mark = ctx.mark("text_matching", `Click the cell that contains "${text}"`);
      } else if (r === 1 && "ABCDE".includes(c))
        text = ["Name", "Region", "Units", "Price", "Total"]["ABCDE".indexOf(c)];
      else if (r > 1 && r - 2 < names.length && "CDE".includes(c))
        text = (rng.int(10, 9999) / (c === "C" ? 1 : 10)).toFixed(c === "C" ? 0 : 2);
      else if (r > 1 && r - 2 < names.length && c === "B")
        text = rng.pick(["North", "South", "East", "West"]);
      if (address === targetCell) mark = ctx.mark("layout_understanding", `Click cell ${address}`);
      body += `<td${mark} class="${"CDE".includes(c) ? "n" : ""}">${text}</td>`;
    }
    body += "</tr>";
  }
  const sheets = rng.sample(
    ["Summary", "Q1", "Q2", "Q3", "Q4", "Raw data", "Pivot", "Notes"],
    rng.int(3, 5),
  );
  ctx.absent.push(
    `Switch to the sheet named "${rng.pick(["Forecast", "Archive", "Lookup"])}"`,
    `Click the cell that contains "${rng.pick(W.first)}"`,
  );
  return `
  ${menuBar(ctx, W.sheetMenus)}
  <div class="toolbar">${bar1.map((n) => ctx.iconButton(n, "the toolbar")).join("")}<span class="sep"></span><span class="dd" style="min-width:9em"${ctx.mark("layout_understanding", "Open the font name drop-down in the toolbar")}>Liberation Sans <i>▾</i></span><span class="dd"${ctx.mark("layout_understanding", "Open the font size drop-down in the toolbar")}>10 pt <i>▾</i></span><span class="sep"></span>${bar2.map((n) => ctx.iconButton(n, "the toolbar")).join("")}${tools}</div>
  <div class="formula"><span class="namebox"${ctx.mark("layout_understanding", "Click the Name Box to the left of the formula bar")}>${targetCell}</span><span class="fx">ƒx</span><span class="finput"${ctx.mark("layout_understanding", "Click into the formula input line")}>=SUM(C2:C${rows})</span></div>
  <div class="grid grow"><table>${head}${body}</table></div>
  <div class="sheettabs">${sheets.map((s, i) => `<span class="st ${i === 0 ? "on" : ""}"${ctx.mark("text_matching", `Switch to the sheet named "${s}"`)}>${s}</span>`).join("")}<span class="add"${ctx.mark("layout_understanding", "Add a new sheet with the plus button next to the sheet tabs")}>+</span><span class="grow"></span><span class="zl">Zoom</span>${slider(ctx, "zoom", " in the status bar")}</div>`;
}

function imageEditor(ctx) {
  const { rng } = ctx;
  const toolNames = [
    "mouse-pointer",
    "move",
    "crop",
    "wand-sparkles",
    "pipette",
    "pencil",
    "paintbrush",
    "eraser",
    "paint-bucket",
    "pen-tool",
    "type",
    "ruler",
    "hand",
    "zoom-in",
    "rotate-cw",
    "flip-horizontal",
  ].filter((n) => ICON_NAMES.includes(n));
  const tools = rng
    .shuffle(toolNames)
    .map((n) => ctx.iconButton(n, "the toolbox"))
    .join("");
  const layers = rng.sample(W.layers, rng.int(5, 8));
  const eyeOf = rng.pick(layers);
  const layerRows = layers
    .map(
      (l, i) =>
        `<div class="row lay ${i === 1 ? "sel" : ""}"><span class="eye"${l === eyeOf ? ctx.mark("layout_understanding", `Toggle the visibility of the layer "${l}" with its eye icon`) : ""}>${ctx.plainIcon("eye")}</span><span class="thumbn" style="background:hsl(${rng.int(0, 359)} 45% 55%)"></span><span${ctx.mark("text_matching", `Select the layer named "${l}"`)}>${l}</span></div>`,
    )
    .join("");
  const swatches = Array.from(
    { length: 32 },
    (_, i) =>
      `<i class="sw" style="background:hsl(${(i * 37) % 360} ${40 + (i % 4) * 15}% ${35 + (i % 5) * 10}%)"></i>`,
  ).join("");
  const shapes = Array.from(
    { length: 7 },
    () =>
      `<i style="position:absolute;left:${rng.int(5, 75)}%;top:${rng.int(5, 70)}%;width:${rng.int(8, 25)}%;height:${rng.int(8, 30)}%;background:hsl(${rng.int(0, 359)} 55% ${rng.int(35, 70)}%);border-radius:${rng.pick(["0", "50%", "12px"])};opacity:.85"></i>`,
  ).join("");
  const history = [
    "Open",
    "Crop to selection",
    "Levels",
    "Gaussian blur",
    "Paintbrush",
    "Fill",
    "Scale layer",
  ];
  ctx.absent.push(
    `Select the layer named "${rng.pick(W.layers.filter((l) => !layers.includes(l)))}"`,
    "Open the Animation panel tab",
  );
  return `
  ${menuBar(ctx, W.imageMenus)}
  <div class="toolbar opts"><label>Size</label>${stepper(ctx, "Size", " in the tool options bar")}<label>Opacity</label>${slider(ctx, "Opacity", " in the tool options bar")}<label>Mode</label><span class="dd"${ctx.mark("layout_understanding", "Open the Mode drop-down in the tool options bar")}>Normal <i>▾</i></span><span class="cb"><i class="box"${ctx.mark("layout_understanding", "Tick the Antialiasing checkbox in the tool options bar")}></i>Antialiasing</span><span class="grow"></span>${ctx.iconButton("undo-2", "the tool options bar")}${ctx.iconButton("redo-2", "the tool options bar")}</div>
  <div class="body row-flex grow">
    <div class="toolbox">${tools}<div class="fgbg"><i style="background:#1f1f1f"${ctx.mark("layout_understanding", "Click the foreground color swatch below the tools")}></i><i style="background:#f4f4f4"></i></div></div>
    <div class="canvas grow"><div class="art">${shapes}</div></div>
    <div class="dock" style="width:17%">
      <div class="hd"><span class="pt on">Layers</span><span class="pt"${ctx.mark("text_matching", "Switch the dock to the Channels tab")}>Channels</span><span class="pt"${ctx.mark("text_matching", "Switch the dock to the Paths tab")}>Paths</span></div>
      <div class="optrow"><label>Opacity</label>${slider(ctx, "layer opacity", " in the Layers dock")}</div>
      ${layerRows}
      <div class="btnrow">${ctx.iconButton("file-plus", "the Layers dock buttons", "sm")}${ctx.iconButton("copy", "the Layers dock buttons", "sm")}${ctx.iconButton("lock", "the Layers dock buttons", "sm")}${ctx.iconButton("trash-2", "the Layers dock buttons", "sm")}</div>
      <div class="hd"><span class="pt on">Swatches</span></div><div class="swatches">${swatches}</div>
      <div class="hd"><span class="pt on">History</span></div>${history.map((h) => `<div class="row"${ctx.mark("text_matching", `Go back to the "${h}" step in the History list`)}>${h}</div>`).join("")}
    </div>
  </div>
  <div class="status"><span>${rng.int(1200, 6000)} × ${rng.int(900, 4000)} px</span><span class="dd"${ctx.mark("layout_understanding", "Open the zoom level drop-down in the status bar")}>${rng.pick([25, 33, 50, 66, 100, 200])}% <i>▾</i></span><span class="grow"></span><span>RGB · 8-bit</span></div>`;
}

function settingsApp(ctx) {
  const { rng } = ctx;
  const cats = rng.sample(W.categories, rng.int(9, 14));
  const toggles = rng.sample(W.settings, rng.int(5, 8));
  const drops = rng.sample(W.dropdowns, rng.int(2, 4));
  const slid = rng.sample(W.sliders, rng.int(2, 3));
  const steps = rng.sample(W.steppers, 2);
  const checks = rng.sample(
    W.settings.filter((s) => !toggles.includes(s)),
    3,
  );
  const rowsHtml = rng
    .shuffle([
      ...toggles.map(
        (t) =>
          `<div class="set"><span${ctx.mark("text_matching", `Click the "${t}" setting label`)}>${t}</span><span class="grow"></span><i class="sw2 ${rng.chance(0.5) ? "on" : ""}"${ctx.mark("layout_understanding", `Flip the switch for "${t}"`)}><b></b></i></div>`,
      ),
      ...drops.map(
        ([l, o]) =>
          `<div class="set"><span>${l}</span><span class="grow"></span><span class="dd" style="min-width:10em"${ctx.mark("layout_understanding", `Open the drop-down for "${l}"`)}>${rng.pick(o)} <i>▾</i></span></div>`,
      ),
      ...slid.map(
        (l) =>
          `<div class="set"><span>${l}</span><span class="grow"></span>${slider(ctx, l, "")}</div>`,
      ),
      ...steps.map(
        (l) =>
          `<div class="set"><span>${l}</span><span class="grow"></span>${stepper(ctx, l, "")}</div>`,
      ),
      ...checks.map(
        (l) =>
          `<div class="set"><span class="cb"><i class="box"${ctx.mark("layout_understanding", `Tick the checkbox next to "${l}"`)}></i>${l}</span></div>`,
      ),
    ])
    .join("");
  ctx.absent.push(
    `Flip the switch for "${rng.pick(W.settings.filter((s) => !toggles.includes(s) && !checks.includes(s)))}"`,
    `Open the "${rng.pick(W.categories.filter((c) => !cats.includes(c)))}" settings category`,
  );
  return `
  <div class="body row-flex grow">
    <div class="side" style="width:19%"><div class="searchbox"${ctx.mark("layout_understanding", "Click into the search field at the top of the sidebar")}>${ctx.plainIcon("search")}<span>Search settings</span></div>${cats.map((c, i) => `<div class="row ${i === 2 ? "sel" : ""}"${ctx.mark("text_matching", `Open the "${c}" settings category`)}>${c}</div>`).join("")}</div>
    <div class="grow pane"><h2>${cats[2]}</h2><div class="card">${rowsHtml}</div>
      <div class="actions"><span class="grow"></span><button class="btn"${ctx.mark("text_matching", "Click the Reset to defaults button")}>Reset to defaults</button><button class="btn"${ctx.mark("text_matching", "Click Cancel")}>Cancel</button><button class="btn pri"${ctx.mark("text_matching", "Click Apply")}>Apply</button></div>
    </div>
  </div>`;
}

function fileManager(ctx) {
  const { rng } = ctx;
  const places = rng.sample(W.folders, rng.int(6, 9));
  const items = rng.sample(W.docs, rng.int(10, 16));
  const dates = items.map(
    () =>
      `2025-${String(rng.int(1, 12)).padStart(2, "0")}-${String(rng.int(1, 28)).padStart(2, "0")}`,
  );
  const crumbs = ["Home", rng.pick(places), rng.pick(["2025", "Clients", "Drafts"])];
  const byDate = rng.int(0, items.length - 1);
  const uniqueDate = dates.filter((d) => d === dates[byDate]).length === 1;
  const rows = items
    .map(
      (f, i) =>
        `<tr><td${ctx.mark("text_matching", rng.pick([`Select the file "${f}"`, `Click "${f}" in the file list`]))}><span class="fi">${ctx.plainIcon("file-text")}</span>${f}</td><td class="n">${rng.int(4, 9800)} kB</td><td${i === byDate && uniqueDate ? ctx.mark("layout_understanding", `Click the modified date of the file "${f}"`) : ""}>${dates[i]}</td></tr>`,
    )
    .join("");
  ctx.absent.push(
    `Select the file "${rng.pick(W.docs.filter((d) => !items.includes(d)))}"`,
    `Open "${rng.pick(W.folders.filter((p) => !places.includes(p)))}" from the sidebar`,
  );
  return `
  <div class="toolbar">${[
    "house",
    "refresh-cw",
    "search",
    "grid-3x3",
    "funnel",
    "file-plus",
    "trash-2",
    "share-2",
  ]
    .filter((n) => ICON_NAMES.includes(n))
    .map((n) => ctx.iconButton(n, "the toolbar"))
    .join(
      "",
    )}<span class="sep"></span><div class="crumbs">${crumbs.map((c, i) => `<span${ctx.mark("layout_understanding", `Go to "${c}" using the ${ordinal(i + 1)} part of the path bar`)}>${c}</span>`).join("<i>›</i>")}</div></div>
  <div class="body row-flex grow">
    <div class="side" style="width:15%"><div class="hd">PLACES</div>${places.map((p) => `<div class="row"${ctx.mark("text_matching", `Open "${p}" from the sidebar`)}><span class="fi">${ctx.plainIcon("folder")}</span>${p}</div>`).join("")}</div>
    <div class="grow list"><table><tr><th${ctx.mark("layout_understanding", "Sort the list by name using the column header")}>Name</th><th${ctx.mark("layout_understanding", "Sort the list by size using the column header")}>Size</th><th${ctx.mark("layout_understanding", "Sort the list by date using the column header")}>Modified</th></tr>${rows}</table></div>
  </div>
  <div class="status"><span>${items.length} items</span><span class="grow"></span><span>${rng.int(12, 480)} GB free</span></div>`;
}

function mailApp(ctx) {
  const { rng } = ctx;
  const folders = rng.sample(W.mailFolders, rng.int(6, 9));
  const subjects = rng.sample(W.subjects, rng.int(9, 14));
  const senders = subjects.map(() => `${rng.pick(W.first)} ${rng.pick(W.people)}`);
  const starOf = rng.int(0, subjects.length - 1);
  const badge = rng.pick(folders);
  const list = subjects
    .map(
      (s, i) =>
        `<div class="msg ${i === 0 ? "sel" : ""}"><span class="star"${i === starOf ? ctx.mark("layout_understanding", `Star the message with the subject "${s}"`) : ""}>${ctx.plainIcon("star")}</span><span class="from">${senders[i]}</span><span class="subj"${ctx.mark("text_matching", `Open the message "${s}"`)}>${s}</span><span class="when">${rng.int(1, 28)} ${rng.pick(["Jan", "Feb", "Mar", "Apr", "May"])}</span></div>`,
    )
    .join("");
  ctx.absent.push(
    `Open the message "${rng.pick(W.subjects.filter((s) => !subjects.includes(s)))}"`,
    `Open the "${rng.pick(W.mailFolders.filter((f) => !folders.includes(f)))}" folder`,
  );
  return `
  <div class="toolbar"><button class="btn pri"${ctx.mark("text_matching", "Start a new message with the Compose button")}>Compose</button><span class="sep"></span>${[
    "reply",
    "reply-all",
    "forward",
    "archive",
    "trash-2",
    "flag",
    "tag",
    "printer",
  ]
    .filter((n) => ICON_NAMES.includes(n))
    .map((n) => ctx.iconButton(n, "the message toolbar"))
    .join(
      "",
    )}<span class="grow"></span><div class="searchbox" style="width:18em"${ctx.mark("layout_understanding", "Click into the mail search field")}>${ctx.plainIcon("search")}<span>Search mail</span></div>${ctx.iconButton("settings", "the message toolbar")}</div>
  <div class="body row-flex grow">
    <div class="side" style="width:14%">${folders.map((f) => `<div class="row"${ctx.mark("text_matching", `Open the "${f}" folder`)}>${f}<span class="grow"></span>${f === badge ? `<b class="badge"${ctx.mark("layout_understanding", `Click the unread count next to "${f}"`)}>${rng.int(2, 48)}</b>` : ""}</div>`).join("")}</div>
    <div class="msgs" style="width:38%">${list}</div>
    <div class="grow read"><h2>${subjects[0]}</h2><p class="meta">From ${senders[0]}</p><p>${rng.pick(W.prose)}</p><p>${rng.pick(W.prose)}</p><div class="actions"><button class="btn"${ctx.mark("text_matching", "Click the Reply button under the message")}>Reply</button><button class="btn"${ctx.mark("text_matching", "Click the Forward button under the message")}>Forward</button></div></div>
  </div>`;
}

function docEditor(ctx) {
  const { rng } = ctx;
  const groups = [
    ["scissors", "copy", "clipboard-paste"],
    ["bold", "italic", "underline", "strikethrough", "superscript", "subscript", "highlighter"],
    ["align-left", "align-center", "align-right", "align-justify", "list", "list-ordered"],
    ["image", "table", "link", "quote"],
    ["spell-check", "printer", "search"],
  ];
  const ribbon = groups
    .map(
      (g) =>
        `<span class="rg">${g
          .filter((n) => ICON_NAMES.includes(n))
          .map((n) => ctx.iconButton(n, "the ribbon"))
          .join("")}</span>`,
    )
    .join("");
  const paras = rng.sample(W.prose, 4);
  const which = rng.int(0, paras.length - 1);
  const words = paras[which].split(" ");
  // A pair of neighbouring words that occurs once, so the gap is unambiguous.
  let at = rng.int(2, words.length - 3);
  const body = paras
    .map((p, i) => {
      if (i !== which) return `<p>${p}</p>`;
      const spans = words
        .map(
          (w, j) =>
            `<span${j === at ? ' data-w="a"' : j === at + 1 ? ' data-w="b"' : ""}>${w}</span>`,
        )
        .join(" ");
      return `<p${ctx.mark("fine_grained_manipulation", `Place the text cursor between the words "${words[at].replace(/[.,]/g, "")}" and "${words[at + 1].replace(/[.,]/g, "")}" in the ${ordinal(i + 1)} paragraph`, { type: "between" })}>${spans}</p>`;
    })
    .join("");
  ctx.absent.push("Open the Mailings ribbon tab", "Click the Track Changes button in the ribbon");
  return `
  <div class="rtabs">${W.ribbonTabs.map((t, i) => `<span class="rt ${i === 0 ? "on" : ""}"${ctx.mark("text_matching", `Open the ${t} ribbon tab`)}>${t}</span>`).join("")}</div>
  <div class="toolbar ribbon"><span class="dd" style="min-width:9em"${ctx.mark("layout_understanding", "Open the paragraph style drop-down in the ribbon")}>Body Text <i>▾</i></span><span class="dd" style="min-width:8em"${ctx.mark("layout_understanding", "Open the font name drop-down in the ribbon")}>Carlito <i>▾</i></span>${stepper(ctx, "font size", " in the ribbon")}${ribbon}</div>
  <div class="page-wrap grow"><div class="page"><h1>${rng.pick(["Quarterly review", "Offsite planning notes", "Maintenance policy", "Travel guidelines"])}</h1>${body}</div></div>
  <div class="status"><span${ctx.mark("text_matching", "Click the page count in the status bar")}>Page 1 of ${rng.int(2, 14)}</span><span${ctx.mark("text_matching", "Click the word count in the status bar")}>${rng.int(300, 5200)} words</span><span class="grow"></span><span class="zl">Zoom</span>${slider(ctx, "zoom", " in the status bar")}</div>`;
}

function cadApp(ctx) {
  const { rng } = ctx;
  const tools = rng.sample(W.cadTools, rng.int(14, 20));
  const icons = ctx.freshIcons(0);
  const pool = rng.shuffle(
    [
      "ruler",
      "grid-3x3",
      "magnet",
      "layers",
      "move",
      "rotate-cw",
      "rotate-ccw",
      "flip-horizontal",
      "zoom-in",
      "zoom-out",
      "maximize",
      "eye",
      "lock",
      "palette",
      "history",
      "save",
      "printer",
      "undo-2",
      "redo-2",
    ].filter((n) => ICON_NAMES.includes(n)),
  );
  const deco = [
    "square",
    "circle",
    "triangle",
    "spline",
    "slash",
    "diamond",
    "hexagon",
    "pentagon",
    "box",
    "cylinder",
    "cone",
    "torus",
    "frame",
    "component",
    "shapes",
    "waypoints",
    "axis-3d",
    "drafting-compass",
    "move-3d",
    "rotate-3d",
    "scale-3d",
    "scan",
  ].filter((n) => iconSvg(n));
  const ribbon = tools
    .map(
      (t, i) =>
        `<span class="ct"${ctx.mark("text_matching", `Start the ${t} command from the ribbon`)}><i class="ci">${ctx.plainIcon(deco[i % deco.length])}</i><em>${t}</em></span>`,
    )
    .join("");
  const props = rng.sample(W.cadProps, rng.int(6, 9));
  const tree = [
    "Model",
    "Sheet A-101",
    "Sheet A-102",
    "Xrefs",
    "Blocks",
    "Layers",
    "Dimension styles",
    "Text styles",
    "Materials",
  ]
    .map(
      (n) =>
        `<div class="row"${ctx.mark("text_matching", `Select "${n}" in the project browser`)}>${n}</div>`,
    )
    .join("");
  const lines = Array.from(
    { length: 26 },
    () =>
      `<i style="position:absolute;left:${rng.int(2, 90)}%;top:${rng.int(2, 90)}%;width:${rng.int(3, 30)}%;height:1px;background:${rng.pick(["#7fd1ff", "#ffd27f", "#9cff9c", "#e0e0e0"])};transform:rotate(${rng.pick([0, 0, 90, 45, 30, 135])}deg);transform-origin:left"></i>`,
  ).join("");
  const toggles = W.cadToggles
    .map(
      (t) =>
        `<span class="tg ${rng.chance(0.5) ? "on" : ""}"${ctx.mark("text_matching", `Toggle ${t} in the status bar`)}>${t}</span>`,
    )
    .join("");
  ctx.absent.push(
    `Start the ${rng.pick(W.cadTools.filter((t) => !tools.includes(t)))} command from the ribbon`,
    'Toggle "QP" in the status bar',
  );
  return `
  ${menuBar(ctx, ["File", "Edit", "View", "Insert", "Format", "Draw", "Dimension", "Modify", "Parametric", "Window", "Help"])}
  <div class="toolbar">${pool
    .slice(0, 12)
    .map((n) => ctx.iconButton(n, "the quick-access toolbar", "sm"))
    .join("")}${icons}</div>
  <div class="cadribbon">${ribbon}</div>
  <div class="body row-flex grow">
    <div class="side" style="width:12%"><div class="hd">PROJECT BROWSER</div>${tree}</div>
    <div class="canvas dark grow"><div class="art">${lines}</div></div>
    <div class="dock" style="width:15%"><div class="hd">PROPERTIES</div>${props.map(([k, v]) => `<div class="prop"><span>${k}</span><span class="pv"${ctx.mark("layout_understanding", `Click the value of the "${k}" property`)}>${v}</span></div>`).join("")}</div>
  </div>
  <div class="cmd"><span>Command:</span><span class="finput grow"${ctx.mark("layout_understanding", "Click into the command line input")}>_</span></div>
  <div class="status"><span>${rng.int(100, 9999)}.${rng.int(10, 99)}, ${rng.int(100, 9999)}.${rng.int(10, 99)}, 0.00</span><span class="grow"></span>${toggles}</div>`;
}

function webShop(ctx) {
  const { rng } = ctx;
  const nav = rng.sample(W.nav, 6);
  const items = rng.sample(W.shop, rng.int(6, 8));
  const cartOf = rng.pick(items);
  const cards = items
    .map(
      (p) =>
        `<div class="pcard"><div class="pimg" style="background:hsl(${rng.int(0, 359)} 40% 70%)"></div><a${ctx.mark("text_matching", `Open the product page for "${p}"`)}>${p}</a><div class="price">$${rng.int(9, 240)}.${rng.pick(["00", "50", "99"])}</div><button class="btn pri"${p === cartOf ? ctx.mark("layout_understanding", `Add "${p}" to the cart with its button`) : ""}>Add to cart</button></div>`,
    )
    .join("");
  const filters = ["In stock", "On sale", "Free shipping", "New arrivals"];
  const pageAt = rng.int(2, 5);
  ctx.absent.push(
    `Open the product page for "${rng.pick(W.shop.filter((p) => !items.includes(p)))}"`,
    'Click the "Sign up for the newsletter" button',
  );
  return `
  <div class="webnav"><b class="brand">Northwind Outfitters</b>${nav.map((n) => `<a${ctx.mark("text_matching", `Go to "${n}" in the site navigation`)}>${n}</a>`).join("")}<span class="grow"></span><div class="searchbox" style="width:16em"${ctx.mark("layout_understanding", "Click into the site search box")}>${ctx.plainIcon("search")}<span>Search products</span></div>${ctx.iconButton("heart", "the site header")}${ctx.iconButton("shopping-cart", "the site header")}${ctx.iconButton("user", "the site header")}</div>
  <div class="body row-flex grow web">
    <div class="side" style="width:17%"><div class="hd">FILTERS</div>${filters.map((f) => `<div class="row"><span class="cb"><i class="box"${ctx.mark("layout_understanding", `Tick the "${f}" filter checkbox`)}></i>${f}</span></div>`).join("")}<div class="hd">PRICE</div><div class="row">${slider(ctx, "maximum price", "")}</div></div>
    <div class="grow"><div class="cards">${cards}</div><div class="pager">${[1, 2, 3, 4, 5].map((n) => `<span class="pg ${n === 1 ? "on" : ""}"${n === pageAt ? ctx.mark("layout_understanding", `Go to page ${n} of the results`) : ""}>${n}</span>`).join("")}<span class="pg"${ctx.mark("text_matching", "Go to the next page of results")}>Next ›</span></div></div>
  </div>`;
}

const TEMPLATES = {
  ide: ["Code — workspace", ide],
  sheet: ["Budget draft.ods — Spreadsheet", sheet],
  image: ["Poster.xcf — Image Editor", imageEditor],
  settings: ["Settings", settingsApp],
  files: ["Files", fileManager],
  mail: ["Mail", mailApp],
  doc: ["Offsite agenda.odt — Writer", docEditor],
  cad: ["Floor plan.dwg — Drafting", cadApp],
  web: ["Northwind Outfitters — Browser", webShop],
};

// Which applications each slice draws, and at what size. "std" follows
// OSWorld-G (1080p and 720p desktop apps), "hidpi" follows ScreenSpot-Pro
// (2.5K–4K professional tools, targets under 1% of the screen), "easy"
// follows ScreenSpot-v2 (large, mostly labelled targets).
const SLICES = {
  std: {
    apps: ["ide", "sheet", "image", "settings", "files", "mail", "doc"],
    screens: [
      [1920, 1080, 7],
      [1280, 720, 3],
    ],
    font: [12, 14],
    zoom: [1, 1],
  },
  hidpi: {
    apps: ["ide", "sheet", "image", "cad", "cad", "doc", "files"],
    screens: [
      [2560, 1440, 5],
      [3840, 2160, 4],
      [1920, 1200, 1],
    ],
    font: [11, 13],
    zoom: [1, 1.5],
  },
  easy: {
    apps: ["web", "web", "settings", "mail", "files"],
    screens: [
      [1280, 720, 5],
      [1366, 768, 5],
    ],
    font: [15, 17],
    zoom: [1, 1],
  },
};

const CSS = fs.readFileSync(path.join(HERE, "scene.css"), "utf8");

function buildScene(rng, sliceName) {
  const slice = SLICES[sliceName];
  const app = rng.pick(slice.apps);
  const weighted = slice.screens.flatMap(([w, h, weight]) => Array(weight).fill([w, h]));
  const [width, height] = rng.pick(weighted);
  const font = rng.int(slice.font[0], slice.font[1]);
  // 4K screens are rarely used unscaled: zoom there, as a desktop would.
  const zoom =
    width >= 3800 ? rng.pick([1, 1.25, 1.5]) : width >= 2500 ? rng.pick([1, 1, 1.25]) : 1;
  const theme = rng.pick(["light", "light", "dark", "slate"]);
  const chrome = rng.pick(["mac", "win", "gnome"]);
  const family = rng.pick(["Inter", "DejaVu Sans", "Carlito", "Liberation Sans"]);
  const ctx = makeContext(rng);
  // Half the ordinary-resolution scenes show the window on a desktop, not
  // maximized, as most OSWorld-G screenshots do.
  const desktop = sliceName !== "hidpi" && rng.chance(0.5);
  const inset = `${rng.int(0, 5)}vh ${rng.int(0, 9)}vw ${rng.int(0, 6)}vh ${rng.int(0, 9)}vw`;
  const clock = `${rng.pick(["Mon", "Tue", "Wed", "Thu", "Fri"])} ${rng.int(1, 28)} ${rng.pick(["Mar", "Jun", "Sep", "Nov"])}  ${rng.int(8, 19)}:${String(rng.int(0, 59)).padStart(2, "0")}`;
  const [title, render] = TEMPLATES[app];
  const inner = render(ctx);
  const html = `<!doctype html><html><head><meta charset="utf-8"><style>${CSS}</style></head>
<body class="${theme} ${chrome}" style="font-size:${font}px;font-family:'${family}',sans-serif;zoom:${zoom}">
${desktop ? `<div class="desk"><div class="topbar"><span${ctx.mark("text_matching", "Open the Activities overview from the top bar")}>Activities</span><span class="grow"></span><span${ctx.mark("text_matching", "Click the clock in the top bar")}>${clock}</span><span class="grow"></span><span class="tray"${ctx.mark("layout_understanding", "Open the system menu at the right end of the top bar")}>${ctx.plainIcon("wifi")}${ctx.plainIcon("volume-1")}${ctx.plainIcon("battery-medium")}</span></div><div class="deskarea" style="padding:${inset}">` : ""}
<div class="app ${desktop ? "windowed" : ""}">${windowChrome(ctx, title, chrome)}${inner}</div>${desktop ? "</div></div>" : ""}</body></html>`;
  return { app, width, height, html, ctx, theme, chrome, zoom, font };
}

// Runs in the page: where each marked element is, and whether a click at
// its middle would actually reach it.
function measure() {
  const out = {};
  const zoomOf = () => parseFloat(getComputedStyle(document.body).zoom || "1");
  const rectOf = (el) => {
    const r = el.getBoundingClientRect();
    return [r.left, r.top, r.right, r.bottom];
  };
  for (const el of document.querySelectorAll("[data-g]")) {
    const fine = el.dataset.fine ? JSON.parse(el.dataset.fine) : null;
    let box = rectOf(el);
    if (fine && fine.type === "slider") {
      const x = box[0] + (box[2] - box[0]) * fine.p;
      const half = Math.max(4, (box[2] - box[0]) * 0.025);
      box = [x - half, box[1], x + half, box[3]];
    } else if (fine && fine.type === "between") {
      const a = el.querySelector('[data-w="a"]');
      const b = el.querySelector('[data-w="b"]');
      const ra = a.getBoundingClientRect();
      const rb = b.getBoundingClientRect();
      if (Math.abs(ra.top - rb.top) > 2) continue; // the pair wrapped onto two lines
      const slack = (ra.bottom - ra.top) * 0.28;
      box = [ra.right - slack, ra.top, rb.left + slack, ra.bottom];
    }
    const cx = (box[0] + box[2]) / 2;
    const cy = (box[1] + box[3]) / 2;
    const top = document.elementFromPoint(cx, cy);
    const reachable = top && (el === top || el.contains(top) || top.contains(el));
    const inside =
      box[0] >= 0 && box[1] >= 0 && box[2] <= window.innerWidth && box[3] <= window.innerHeight;
    if (reachable && inside && box[2] - box[0] >= 3 && box[3] - box[1] >= 3)
      out[el.dataset.g] = box;
  }
  void zoomOf;
  return out;
}

// How many of each kind of instruction to keep per scene, on average: the
// category mix of OSWorld-G, with refusals at its share of the whole set.
const CATEGORY_WEIGHT = {
  text_matching: 0.44,
  element_recognition: 0.36,
  layout_understanding: 0.1,
  fine_grained_manipulation: 0.1,
};
const REFUSAL_SHARE = 0.09;

async function main() {
  const args = process.argv.slice(2);
  const flag = (name, fallback) =>
    args.includes(name) ? Number(args[args.indexOf(name) + 1]) : fallback;
  const scenesPerSlice = flag("--scenes", 60);
  const perScene = flag("--per-scene", 4);
  const seed = flag("--seed", 7);
  const outDir = path.join(HERE, "data/own");
  fs.rmSync(outDir, { recursive: true, force: true });
  fs.mkdirSync(outDir, { recursive: true });

  const browser = await chromium.launch();
  const lines = [];
  for (const sliceName of Object.keys(SLICES)) {
    for (let n = 0; n < scenesPerSlice; n++) {
      const rng = rngFrom(seed * 100003 + Object.keys(SLICES).indexOf(sliceName) * 7919 + n);
      const scene = buildScene(rng, sliceName);
      // The fine-grained hints travel as attributes so the page can use them.
      let html = scene.html;
      scene.ctx.targets.forEach((t, i) => {
        if (t.fine)
          html = html.replace(
            ` data-g="${i}"`,
            ` data-g="${i}" data-fine='${JSON.stringify(t.fine)}'`,
          );
      });
      const page = await browser.newPage({
        viewport: { width: scene.width, height: scene.height },
        deviceScaleFactor: 1,
      });
      await page.setContent(html);
      const boxes = await page.evaluate(measure);
      const name = `${sliceName}-${String(n).padStart(3, "0")}-${scene.app}.png`;
      await page.screenshot({ path: path.join(outDir, name) });
      await page.close();

      // Instructions must be unambiguous: drop any wording used twice.
      const seen = {};
      scene.ctx.targets.forEach((t) => (seen[t.instruction] = (seen[t.instruction] || 0) + 1));
      const usable = scene.ctx.targets
        .map((t, i) => ({ ...t, box: boxes[i] }))
        .filter((t) => t.box && seen[t.instruction] === 1);
      const chosen = [];
      const byCategory = {};
      usable.forEach((t) => (byCategory[t.category] = byCategory[t.category] || []).push(t));
      for (let k = 0; k < perScene; k++) {
        let roll = rng.next();
        let category = "text_matching";
        for (const [name2, weight] of Object.entries(CATEGORY_WEIGHT)) {
          if ((roll -= weight) < 0) {
            category = name2;
            break;
          }
        }
        const pool = (
          byCategory[category] && byCategory[category].length ? byCategory[category] : usable
        ).filter((t) => !chosen.includes(t));
        if (pool.length) chosen.push(rng.pick(pool));
      }
      const base = {
        source: `own-${sliceName}`,
        image: `own/${name}`,
        size: [scene.width, scene.height],
        app: scene.app,
        theme: scene.theme,
      };
      chosen.forEach((t, k) => {
        lines.push({
          id: `${sliceName}-${n}-${k}`,
          ...base,
          group: t.category,
          instruction: t.instruction,
          kind: "box",
          box: t.box.map((v) => Math.round(v * 10) / 10),
        });
      });
      if (scene.ctx.absent.length && rng.chance(REFUSAL_SHARE * perScene)) {
        lines.push({
          id: `${sliceName}-${n}-absent`,
          ...base,
          group: "refusal",
          instruction: rng.pick(scene.ctx.absent),
          kind: "refusal",
        });
      }
    }
  }
  await browser.close();
  fs.writeFileSync(
    path.join(HERE, "own.jsonl"),
    lines.map((l) => JSON.stringify(l)).join("\n") + "\n",
  );
  const count = {};
  lines.forEach(
    (l) => (count[`${l.source} ${l.group}`] = (count[`${l.source} ${l.group}`] || 0) + 1),
  );
  console.log(`${lines.length} items`, count);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
