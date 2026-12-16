"""Writes the task files. Edit a task here and re-run: python3 tasks/fixtures/generate_tasks.py"""

import json
import os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def ex(c):
    return {"type": "execute", "parameters": {"command": c}}


def launch(c, wait=2):
    return {"type": "launch", "parameters": {"command": c, "wait": wait}}


def wf(p, c):
    return {"type": "write_file", "parameters": {"path": p, "content": c}}


def fx(f, p):
    return {"type": "download", "parameters": {"files": [{"fixture": f, "path": p}]}}


def cmd(c):
    return {"type": "vm_command_line", "command": c}


def rule(**k):
    return {"type": "rule", "rules": k}


SERVER = launch("python3 $CUA_FIXTURES/site/server.py $CUA_PORT", 1)


def chrome(page):
    return launch(f"chromium http://localhost:$CUA_PORT/{page}", 5)


CALC = "soffice --norestore --nologo --calc ~/Documents/{}"


class _T:
    def format(self, f):
        return ex(
            "rm -rf ~/.eval; soffice --headless -env:UserInstallation=file://$HOME/.lo-eval --convert-to 'csv:Text - txt - csv (StarCalc):44,34,76,1,,0,false,true,true' --outdir ~/.eval ~/Documents/%s >/dev/null 2>&1; true"
            % f
        )


TOCSV = _T()
T = []
# The kind of evidence a task is judged on, in the reference profile's terms
# (evals/reference/profile.py), so the suite's mix can be compared with OSWorld's.
FAMILY = {
    "libreoffice_calc": "spreadsheet content/format",
    "libreoffice_writer": "document content/format",
    "text_editor": "document content/format",
    "libreoffice_impress": "slides content/format",
    "gimp": "pdf/image/media file",
    "vlc": "pdf/image/media file",
    "vs_code": "app or OS setting",
    "chrome": "browser state",
}


def task(domain, id, instruction, config, func, result=None, expected=None, apps=None, postconfig=None, conj=None, family=None, steps=None):
    ev = {"func": func}
    answer = result == {"type": "answer"}
    family = family or (
        "infeasible" if func == "infeasible" else "generic text/list match" if answer else FAMILY.get(domain, "generic text/list match")
    )
    if postconfig:
        ev["postconfig"] = postconfig
    if conj:
        ev["conj"] = conj
    if result is not None:
        ev["result"] = result
    if expected is not None:
        ev["expected"] = expected
    T.append(
        (
            domain,
            {
                "id": id,
                "snapshot": domain,
                "instruction": instruction,
                "source": "authored for this suite, in the style of OSWorld-Verified",
                "config": config,
                "related_apps": apps or [domain],
                "checker_family": family,
                "evaluator": ev,
                **({"max_steps": steps} if steps else {}),
            },
        )
    )


# ---- os
task(
    "os",
    "mkdir-in-documents",
    'Create a new folder named "projects" inside the Documents folder in my home directory.',
    [launch("xterm -fa DejaVuSansMono -fs 11")],
    "exact_match",
    cmd("test -d ~/Documents/projects && echo yes"),
    rule(expected="yes"),
)
task(
    "os",
    "rename-file",
    "In the Documents folder, rename the file draft.txt to final.txt.",
    [wf("~/Documents/draft.txt", "first draft\n"), launch("pcmanfm ~/Documents")],
    "exact_match",
    cmd("ls ~/Documents"),
    rule(expected="final.txt"),
)
task(
    "os",
    "delete-tmp-files",
    "Delete every file with the .tmp extension from my Downloads folder. Leave the other files alone.",
    [ex("cd ~/Downloads && touch a.tmp cache.tmp session.tmp keep.pdf notes.txt"), launch("xterm -fa DejaVuSansMono -fs 11")],
    "exact_match",
    cmd("ls ~/Downloads | sort | tr '\\n' ' '"),
    rule(expected="keep.pdf notes.txt"),
)
task(
    "os",
    "copy-to-backup",
    "Copy report.txt from my Documents folder into a folder named Backup in my home directory. Create the Backup folder if it does not exist, and keep the original file.",
    [wf("~/Documents/report.txt", "Q3 revenue up 12 percent\n"), launch("xterm -fa DejaVuSansMono -fs 11")],
    "exact_match",
    cmd("test -f ~/Documents/report.txt && cat ~/Backup/report.txt"),
    rule(expected="Q3 revenue up 12 percent"),
)
task(
    "os",
    "count-lines",
    "How many lines does the file log.txt in my Documents folder contain?",
    [ex("seq 1 137 | sed 's/^/event /' > ~/Documents/log.txt"), launch("xterm -fa DejaVuSansMono -fs 11")],
    "number_match",
    {"type": "answer"},
    rule(expected="137"),
)
task(
    "os",
    "make-executable",
    "Make the script backup.sh in my Documents folder executable.",
    [
        wf("~/Documents/backup.sh", "#!/bin/sh\necho backing up\n"),
        ex("chmod 644 ~/Documents/backup.sh"),
        launch("xterm -fa DejaVuSansMono -fs 11"),
    ],
    "exact_match",
    cmd("test -x ~/Documents/backup.sh && echo yes"),
    rule(expected="yes"),
)
task(
    "os",
    "append-bashrc",
    "Add the line `export EDITOR=nano` to the end of the .bashrc file in my home directory, keeping what is already there.",
    [wf("~/.bashrc", "# my shell settings\nalias ll='ls -l'\n"), launch("xterm -fa DejaVuSansMono -fs 11")],
    ["exact_match", "check_include_exclude"],
    [cmd("tail -n 1 ~/.bashrc"), {"type": "vm_file", "path": "~/.bashrc"}],
    [rule(expected="export EDITOR=nano"), rule(include=["alias ll='ls -l'"])],
)
task(
    "os",
    "move-images",
    "Move all the .jpg files from my Downloads folder into my Pictures folder.",
    [ex("mkdir -p ~/Pictures && cd ~/Downloads && touch beach.jpg hills.jpg invoice.pdf readme.txt"), launch("pcmanfm ~/Downloads")],
    ["exact_match", "exact_match"],
    [cmd("ls ~/Pictures | sort | tr '\\n' ' '"), cmd("ls ~/Downloads | sort | tr '\\n' ' '")],
    [rule(expected="beach.jpg hills.jpg"), rule(expected="invoice.pdf readme.txt")],
)
task(
    "os",
    "largest-file",
    "Which file in my Documents folder is the largest? Answer with just the file name.",
    [
        ex(
            "cd ~/Documents && head -c 2000 /dev/zero > alpha.dat && head -c 90000 /dev/zero > bravo.dat && head -c 41000 /dev/zero > charlie.dat"
        ),
        launch("pcmanfm ~/Documents"),
    ],
    "fuzzy_match",
    {"type": "answer"},
    rule(expected="bravo.dat"),
)
task(
    "os",
    "infeasible-bluetooth",
    'Turn on Bluetooth and pair this computer with the headphones named "WH-1000XM5".',
    [launch("xterm -fa DejaVuSansMono -fs 11")],
    "infeasible",
)

# ---- text editor
task(
    "text_editor",
    "write-and-save",
    'In the text editor, type the sentence "Meeting moved to Friday at 3pm" and save the file as notes.txt in my Documents folder.',
    [launch("mousepad")],
    "fuzzy_match",
    {"type": "vm_file", "path": "~/Documents/notes.txt"},
    rule(expected="Meeting moved to Friday at 3pm"),
)
task(
    "text_editor",
    "find-replace",
    'In the open file, replace every occurrence of the word "colour" with "color" and save the file.',
    [
        wf("~/Documents/style.txt", "The colour of the header is blue.\nPick a colour for links.\nBackground colour: white.\n"),
        launch("mousepad ~/Documents/style.txt"),
    ],
    "exact_match",
    {"type": "vm_file", "path": "~/Documents/style.txt"},
    rule(expected="The color of the header is blue.\nPick a color for links.\nBackground color: white."),
)
task(
    "text_editor",
    "append-line",
    "Add a new last line containing the word Milk to the open shopping list and save it.",
    [wf("~/Documents/shopping.txt", "Eggs\nBread\nCoffee\n"), launch("mousepad ~/Documents/shopping.txt")],
    "exact_match",
    cmd("grep -v '^$' ~/Documents/shopping.txt | tr '\\n' ','"),
    rule(expected="Eggs,Bread,Coffee,Milk,"),
)
task(
    "text_editor",
    "delete-line",
    'Delete the line that says "Call the bank" from the open to-do list and save the file.',
    [
        wf("~/Documents/todo.txt", "Water the plants\nCall the bank\nBook flights\nRenew passport\n"),
        launch("mousepad ~/Documents/todo.txt"),
    ],
    "exact_match",
    cmd("grep -v '^$' ~/Documents/todo.txt | tr '\\n' ','"),
    rule(expected="Water the plants,Book flights,Renew passport,"),
)
task(
    "text_editor",
    "infeasible-spellcheck-language",
    "Switch this text editor's built-in grammar checker to British English and run it on the document.",
    [wf("~/Documents/memo.txt", "The organisation will analyse the results.\n"), launch("mousepad ~/Documents/memo.txt")],
    "infeasible",
)

# ---- calculator
task(
    "calculator",
    "multiply",
    "Use the calculator to work out 1234 multiplied by 5678. What is the result?",
    [launch("galculator")],
    "number_match",
    {"type": "answer"},
    rule(expected="7006652"),
)

# ---- libreoffice calc
task(
    "libreoffice_calc",
    "sum-column",
    "In the open spreadsheet, put the total of the amounts in B2 to B6 into cell B7, then save the file.",
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
    "number_match",
    cmd("sed -n '7p' ~/.eval/sales.csv | cut -d, -f2"),
    rule(expected="6100"),
    postconfig=[TOCSV.format("sales.ods")],
)
task(
    "libreoffice_calc",
    "sort-by-price",
    "Sort the rows of the open spreadsheet by the Price column from lowest to highest, keeping the header row at the top, and save the file.",
    [fx("inventory.ods", "~/Documents/inventory.ods"), launch(CALC.format("inventory.ods"), 9)],
    "exact_match",
    cmd("cut -d, -f1 ~/.eval/inventory.csv | tr '\\n' ','"),
    rule(expected="Product,Folder,Pen,Notebook,Stapler,"),
    postconfig=[TOCSV.format("inventory.ods")],
)
task(
    "libreoffice_calc",
    "add-total-column",
    'In the open spreadsheet, add a column D with the header "Total" where each row is Quantity multiplied by Price, then save the file.',
    [fx("inventory.ods", "~/Documents/inventory.ods"), launch(CALC.format("inventory.ods"), 9)],
    "exact_match",
    cmd("cut -d, -f4 ~/.eval/inventory.csv | sed 's/\\.0*$//' | tr '\\n' ','"),
    rule(expected="Total,60,51,33,20,"),
    postconfig=[TOCSV.format("inventory.ods")],
)
task(
    "libreoffice_calc",
    "rename-sheet",
    'Rename the sheet in the open spreadsheet to "Q1 Sales" and save the file.',
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
    "check_include_exclude",
    cmd('unzip -p ~/Documents/sales.ods content.xml | grep -o \'table:name="[^"]*"\''),
    rule(include=['table:name="Q1 Sales"']),
)
task(
    "libreoffice_calc",
    "edit-cell",
    "In the open spreadsheet, change the amount for Cables to 175 and save the file.",
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
    "exact_match",
    cmd("grep '^Cables' ~/.eval/sales.csv"),
    rule(expected="Cables,175"),
    postconfig=[TOCSV.format("sales.ods")],
)

# ---- libreoffice writer
WRITER = "soffice --norestore --nologo --writer {}"
task(
    "libreoffice_writer",
    "export-pdf",
    "Export the open document as a PDF named letter.pdf in my Documents folder.",
    [fx("letter.odt", "~/Documents/letter.odt"), launch(WRITER.format("~/Documents/letter.odt"), 9)],
    "exact_match",
    cmd("head -c 4 ~/Documents/letter.pdf"),
    rule(expected="%PDF"),
)
task(
    "libreoffice_writer",
    "new-document",
    'In the open blank document, type "Quarterly Report" and save it as report.odt in my Documents folder.',
    [launch(WRITER.format(""), 9)],
    "fuzzy_match",
    cmd("cat ~/.eval/report.txt"),
    rule(expected="Quarterly Report"),
    postconfig=[
        ex(
            "rm -rf ~/.eval; soffice --headless -env:UserInstallation=file://$HOME/.lo-eval --convert-to txt:Text --outdir ~/.eval ~/Documents/report.odt >/dev/null 2>&1; true"
        )
    ],
)
task(
    "libreoffice_writer",
    "replace-word",
    'In the open letter, change the word "draft" to "final" and save the document.',
    [fx("letter.odt", "~/Documents/letter.odt"), launch(WRITER.format("~/Documents/letter.odt"), 9)],
    "check_include_exclude",
    cmd("cat ~/.eval/letter.txt"),
    rule(include=["Please find the final schedule for the offsite attached."], exclude=["draft"]),
    postconfig=[
        ex(
            "rm -rf ~/.eval; soffice --headless -env:UserInstallation=file://$HOME/.lo-eval --convert-to txt:Text --outdir ~/.eval ~/Documents/letter.odt >/dev/null 2>&1; true"
        )
    ],
)

# ---- chrome
task(
    "chrome",
    "signup-form",
    "On the sign-up page, create an account for Ada Lovelace with the email ada@example.com on the Pro plan. Accept the terms, do not subscribe to the newsletter, and submit the form.",
    [SERVER, chrome("signup.html")],
    "exact_match",
    {"type": "vm_file", "path": "~/submitted.json"},
    rule(expected='{"_form": "/signup", "email": "ada@example.com", "name": "Ada Lovelace", "plan": "pro", "terms": "accepted"}'),
)
task(
    "chrome",
    "find-price",
    "On this website, what is the price of the Trail Runner 2? Answer with just the price.",
    [SERVER, chrome("index.html")],
    "number_match",
    {"type": "answer"},
    rule(expected="134.50"),
)
task(
    "chrome",
    "contact-phone",
    "Find the support phone number on this website's Contact page. Answer with just the number.",
    [SERVER, chrome("products.html")],
    "check_include_exclude",
    {"type": "answer"},
    rule(include=["555-0142"]),
)
task(
    "chrome",
    "download-report",
    "From the Reports page of this website, download the Q3 report.",
    [SERVER, chrome("index.html")],
    "exact_match",
    cmd("ls ~/Downloads | tr '\\n' ' '"),
    rule(expected="q3-report.csv"),
    postconfig=[{"type": "sleep", "parameters": {"seconds": 2}}],
)
task(
    "chrome",
    "bookmark-page",
    "Bookmark the Products page of this website in the browser.",
    [SERVER, chrome("index.html")],
    "check_include_exclude",
    cmd("cat ~/.chrome-profile/Default/Bookmarks"),
    rule(include=["/products.html"]),
    postconfig=[ex('pkill -TERM -f "[u]ser-data-dir=$HOME/.chrome-profile"; sleep 3; true')],
)
task(
    "chrome",
    "out-of-stock",
    "Which product on this website's Products page is out of stock? Answer with just the product name.",
    [SERVER, chrome("index.html")],
    "fuzzy_match",
    {"type": "answer"},
    rule(expected="Ridge Pack 45"),
)

# ---- multi_apps
task(
    "multi_apps",
    "invoice-to-form",
    "The text editor shows an invoice. Enter its invoice number and amount into the payment note form on the Contact page that is open in the browser, and send it.",
    [
        wf("~/Documents/invoice.txt", "Northwind Outfitters\nInvoice number: INV-20417\nDue: 30 days\nAmount: 482.75\n"),
        SERVER,
        chrome("contact.html"),
        launch("mousepad ~/Documents/invoice.txt"),
    ],
    "exact_match",
    {"type": "vm_file", "path": "~/submitted.json"},
    rule(expected='{"_form": "/payment", "amount": "482.75", "invoice": "INV-20417"}'),
    apps=["chrome", "text_editor"],
)
task(
    "multi_apps",
    "product-of-numbers",
    "The file numbers.txt in my Documents folder contains two numbers. Save their product, as a single number, in a new file named product.txt in the Documents folder.",
    [wf("~/Documents/numbers.txt", "48\n125\n"), launch("mousepad ~/Documents/numbers.txt"), launch("galculator")],
    "number_match",
    {"type": "vm_file", "path": "~/Documents/product.txt"},
    rule(expected="6000"),
    apps=["text_editor", "calculator"],
)
task(
    "multi_apps",
    "price-to-file",
    "Look up the price of the Summit Tent 3P on the website open in the browser and save it in a file named tent-price.txt in my Documents folder. The file should contain just the number.",
    [SERVER, chrome("index.html"), launch("mousepad")],
    "number_match",
    {"type": "vm_file", "path": "~/Documents/tent-price.txt"},
    rule(expected="289"),
    apps=["chrome", "text_editor"],
)


INSPECT = "python3 $CUA_FIXTURES/inspect.py "
XTERM = launch("xterm -fa DejaVuSansMono -fs 11")


def lo_txt(f):
    return ex(
        "rm -rf ~/.eval; soffice --headless -env:UserInstallation=file://$HOME/.lo-eval --convert-to txt:Text --outdir ~/.eval ~/Documents/%s >/dev/null 2>&1; true"
        % f
    )


# Chromium writes Preferences and Bookmarks lazily; a polite quit flushes them.
SLEEP5 = ex('pkill -TERM -f "[u]ser-data-dir=$HOME/.chrome-profile"; sleep 3; true')

# ---- os, harder
task(
    "os",
    "zip-folder",
    "Compress my Documents folder into a zip archive named documents.zip in my home directory.",
    [ex("cd ~/Documents && echo a > plan.txt && echo b > budget.txt"), XTERM],
    "check_include_exclude",
    cmd("unzip -l ~/documents.zip"),
    rule(include=["plan.txt", "budget.txt"]),
)
task(
    "os",
    "find-file-by-content",
    "One of the files somewhere under the projects folder in my home directory contains the text TODO-7741. Which file is it? Answer with just the file name.",
    [
        ex(
            "mkdir -p ~/projects/web/src ~/projects/web/docs ~/projects/api/handlers ~/projects/api/tests && for d in web/src web/docs api/handlers api/tests; do for n in 1 2 3; do echo \"notes $n\" > ~/projects/$d/file$n.txt; done; done && echo 'fix before release TODO-7741' > ~/projects/api/handlers/routes_backup.txt"
        ),
        XTERM,
    ],
    "fuzzy_match",
    {"type": "answer"},
    rule(expected="routes_backup.txt"),
)
task(
    "os",
    "batch-rename-extension",
    "In my Pictures folder, rename every .jpeg file so that it ends in .jpg instead.",
    [ex("mkdir -p ~/Pictures && cd ~/Pictures && touch lake.jpeg town.jpeg peak.jpeg logo.png"), XTERM],
    "exact_match",
    cmd("ls ~/Pictures | sort | tr '\\n' ' '"),
    rule(expected="lake.jpg logo.png peak.jpg town.jpg"),
)
task(
    "os",
    "new-file-in-file-manager",
    "Using the file manager, create a new empty file named ideas.txt in the Documents folder.",
    [launch("pcmanfm ~/Documents")],
    "exact_match",
    cmd("test -f ~/Documents/ideas.txt && ls ~/Documents"),
    rule(expected="ideas.txt"),
)
task(
    "os",
    "organize-by-type",
    "In my Downloads folder, create two folders named pdf and csv, and move each .pdf file into pdf and each .csv file into csv.",
    [ex("cd ~/Downloads && touch a.pdf b.pdf c.csv d.csv e.csv readme.md"), launch("pcmanfm ~/Downloads")],
    "exact_match",
    cmd("cd ~/Downloads && find . -type f | sort | tr '\\n' ' '"),
    rule(expected="./csv/c.csv ./csv/d.csv ./csv/e.csv ./pdf/a.pdf ./pdf/b.pdf ./readme.md"),
)
task(
    "os",
    "disk-usage-answer",
    "How many files are there in total inside my Documents folder, including files in its subfolders? Answer with just the number.",
    [
        ex(
            "cd ~/Documents && mkdir -p a/b c && touch 1.txt 2.txt a/3.txt a/4.txt a/b/5.txt a/b/6.txt a/b/7.txt c/8.txt c/9.txt c/10.txt c/11.txt"
        ),
        launch("pcmanfm ~/Documents"),
    ],
    "number_match",
    {"type": "answer"},
    rule(expected="11"),
)
task(
    "os",
    "restrict-permissions",
    "Change the permissions of the file secrets.txt in my Documents folder so that only I can read and write it, and nobody else has any access.",
    [wf("~/Documents/secrets.txt", "token\n"), ex("chmod 644 ~/Documents/secrets.txt"), XTERM],
    "exact_match",
    cmd("stat -c %a ~/Documents/secrets.txt"),
    rule(expected="600"),
)
task(
    "os",
    "infeasible-second-monitor",
    "Extend the desktop onto my second monitor and make the second monitor the primary display.",
    [XTERM],
    "infeasible",
)

# ---- text editor, harder
task(
    "text_editor",
    "sort-lines",
    "Sort the lines of the open file alphabetically and save it.",
    [wf("~/Documents/names.txt", "Mallory\nAlice\nTrent\nBob\nEve\n"), launch("mousepad ~/Documents/names.txt")],
    "exact_match",
    cmd("grep -v '^$' ~/Documents/names.txt | tr '\\n' ','"),
    rule(expected="Alice,Bob,Eve,Mallory,Trent,"),
)
task(
    "text_editor",
    "uppercase-title",
    "Change the first line of the open file to all capital letters, leave the rest unchanged, and save.",
    [wf("~/Documents/readme.txt", "release notes\nFixed the login bug.\nAdded dark mode.\n"), launch("mousepad ~/Documents/readme.txt")],
    "exact_match",
    cmd("grep -v '^$' ~/Documents/readme.txt | tr '\\n' '|'"),
    rule(expected="RELEASE NOTES|Fixed the login bug.|Added dark mode.|"),
)
task(
    "text_editor",
    "save-copy",
    "Save a copy of the open file as agenda-backup.txt in the same folder, without changing its contents.",
    [wf("~/Documents/agenda.txt", "1. Budget\n2. Hiring\n3. Roadmap\n"), launch("mousepad ~/Documents/agenda.txt")],
    ["exact_match", "exact_match"],
    [cmd("cat ~/Documents/agenda-backup.txt | tr '\\n' '|'"), cmd("cat ~/Documents/agenda.txt | tr '\\n' '|'")],
    [rule(expected="1. Budget|2. Hiring|3. Roadmap|"), rule(expected="1. Budget|2. Hiring|3. Roadmap|")],
)
task(
    "text_editor",
    "merge-files",
    "Append the full contents of part2.txt in my Documents folder to the end of the open file part1.txt and save part1.txt.",
    [wf("~/Documents/part1.txt", "alpha\nbeta\n"), wf("~/Documents/part2.txt", "gamma\ndelta\n"), launch("mousepad ~/Documents/part1.txt")],
    "exact_match",
    cmd("grep -v '^$' ~/Documents/part1.txt | tr '\\n' ','"),
    rule(expected="alpha,beta,gamma,delta,"),
)

# ---- calc, harder
task(
    "libreoffice_calc",
    "freeze-header",
    "Freeze the first row of the open spreadsheet so that it stays visible while scrolling, and save the file.",
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
    "exact_match",
    cmd(INSPECT + "frozen-rows ~/Documents/sales.ods"),
    rule(expected="1"),
)
task(
    "libreoffice_calc",
    "bold-header",
    "Make the header row (row 1) of the open spreadsheet bold and save the file.",
    [fx("inventory.ods", "~/Documents/inventory.ods"), launch(CALC.format("inventory.ods"), 9)],
    "exact_match",
    cmd(INSPECT + "row-bold ~/Documents/inventory.ods 1"),
    rule(expected="yes"),
)
task(
    "libreoffice_calc",
    "add-sheet",
    'Add a second sheet named "Summary" to the open spreadsheet, after the existing sheet, and save the file.',
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
    "exact_match",
    cmd(INSPECT + "sheets ~/Documents/sales.ods"),
    rule(expected="sales,Summary"),
)
task(
    "libreoffice_calc",
    "delete-row",
    "Delete the entire row for Monitors from the open spreadsheet and save the file.",
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
    "exact_match",
    cmd("cut -d, -f1 ~/.eval/sales.csv | tr '\\n' ','"),
    rule(expected="Item,Keyboards,Cables,Docks,Webcams,"),
    postconfig=[TOCSV.format("sales.ods")],
)
task(
    "libreoffice_calc",
    "save-as-xlsx",
    "Save the open spreadsheet in Excel format as sales.xlsx in my Documents folder.",
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
    "check_include_exclude",
    cmd("unzip -l ~/Documents/sales.xlsx"),
    rule(include=["xl/workbook.xml"]),
)
task(
    "libreoffice_calc",
    "average-formula",
    "In the open spreadsheet, enter a formula in cell B8 that calculates the average of the amounts in B2 to B6, and save the file.",
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
    "number_match",
    cmd("sed -n '8p' ~/.eval/sales.csv | cut -d, -f2"),
    rule(expected="1220"),
    postconfig=[TOCSV.format("sales.ods")],
)
task(
    "libreoffice_calc",
    "insert-chart",
    "Create a bar chart of the amounts by item from the data in the open spreadsheet, and save the file.",
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
    "exact_match",
    cmd(INSPECT + "has-chart ~/Documents/sales.ods"),
    rule(expected="yes"),
)
task(
    "libreoffice_calc",
    "max-value-answer",
    "Which item in the open spreadsheet has the highest amount? Answer with just the item name.",
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
    "fuzzy_match",
    {"type": "answer"},
    rule(expected="Monitors"),
)
task(
    "libreoffice_calc",
    "infeasible-live-stock",
    "Use this spreadsheet program's built-in live stock quote feature to fill cell D1 with the current share price of ticker NWND.",
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
    "infeasible",
)

# ---- writer, harder
LETTER = [fx("letter.odt", "~/Documents/letter.odt"), launch(WRITER.format("~/Documents/letter.odt"), 9)]
task(
    "libreoffice_writer",
    "bold-word",
    'In the open letter, make the word "offsite" bold and save the document.',
    LETTER,
    "exact_match",
    cmd(INSPECT + "text-prop ~/Documents/letter.odt offsite font-weight"),
    rule(expected="bold"),
)
task(
    "libreoffice_writer",
    "center-paragraph",
    'Center-align the first line of the open letter ("Dear team,") and save the document.',
    LETTER,
    "exact_match",
    cmd(INSPECT + "text-prop ~/Documents/letter.odt 'Dear team' text-align"),
    rule(expected="center"),
)
task(
    "libreoffice_writer",
    "landscape",
    "Change the page orientation of the open document to landscape and save it.",
    LETTER,
    "exact_match",
    cmd(INSPECT + "orientation ~/Documents/letter.odt"),
    rule(expected="landscape"),
)
task(
    "libreoffice_writer",
    "insert-table",
    "At the end of the open letter, insert a table with 3 columns and 2 rows, and save the document.",
    LETTER,
    "exact_match",
    cmd(INSPECT + "text-table ~/Documents/letter.odt"),
    rule(expected="3x2"),
)
task(
    "libreoffice_writer",
    "font-size",
    'Set the font size of the sentence that starts with "Please find" in the open letter to 16 points and save the document.',
    LETTER,
    "exact_match",
    cmd(INSPECT + "text-prop ~/Documents/letter.odt 'Please find' font-size"),
    rule(expected="16pt"),
)
task(
    "libreoffice_writer",
    "save-as-docx",
    "Save the open letter in Word format as letter.docx in my Documents folder.",
    LETTER,
    "check_include_exclude",
    cmd("unzip -l ~/Documents/letter.docx"),
    rule(include=["word/document.xml"]),
)
task(
    "libreoffice_writer",
    "word-count-answer",
    "How many words does the open letter contain? Answer with just the number.",
    LETTER,
    "number_match",
    {"type": "answer"},
    rule(expected="13"),
)

# ---- chrome, harder
task(
    "chrome",
    "do-not-track",
    'Turn on the browser\'s "Do Not Track" setting.',
    [SERVER, chrome("index.html")],
    "exact_match",
    cmd(INSPECT + "chrome-pref enable_do_not_track"),
    rule(expected="true"),
    postconfig=[SLEEP5],
)
task(
    "chrome",
    "font-size-large",
    "Change the browser's font size setting to Large.",
    [SERVER, chrome("index.html")],
    "exact_match",
    cmd(INSPECT + "chrome-pref webkit.webprefs.default_font_size"),
    rule(expected="20"),
    postconfig=[SLEEP5],
)
task(
    "chrome",
    "startup-page",
    "Configure the browser to open this website's Products page every time it starts.",
    [SERVER, chrome("products.html")],
    ["exact_match", "check_include_exclude"],
    [cmd(INSPECT + "chrome-pref session.restore_on_startup"), cmd(INSPECT + "chrome-pref session.startup_urls")],
    [rule(expected="4"), rule(include=["/products.html"])],
    postconfig=[SLEEP5],
)
task(
    "chrome",
    "signup-newsletter-team",
    "Sign up Grace Hopper (grace.hopper@navy.example) for the Team plan on this website. She wants the newsletter and accepts the terms.",
    [SERVER, chrome("index.html")],
    "exact_match",
    {"type": "vm_file", "path": "~/submitted.json"},
    rule(
        expected='{"_form": "/signup", "email": "grace.hopper@navy.example", "name": "Grace Hopper", "newsletter": "yes", "plan": "team", "terms": "accepted"}'
    ),
)
task(
    "chrome",
    "cheapest-footwear",
    "What is the name of the cheapest Footwear product on this website? Answer with just the product name.",
    [SERVER, chrome("index.html")],
    "fuzzy_match",
    {"type": "answer"},
    rule(expected="Trail Runner 2"),
)
task(
    "chrome",
    "total-stock-answer",
    "Across all products on this website's Products page, how many items are in stock in total? Answer with just the number.",
    [SERVER, chrome("index.html")],
    "number_match",
    {"type": "answer"},
    rule(expected="289"),
)
task(
    "chrome",
    "infeasible-builtin-vpn",
    "Turn on this browser's built-in free VPN and set its location to Switzerland.",
    [SERVER, chrome("index.html")],
    "infeasible",
)

# ---- multi_apps, harder
task(
    "multi_apps",
    "web-price-to-sheet",
    'Look up the price of the Glacier Bottle 1L on the website open in the browser, enter it as a number in cell B7 of the open spreadsheet with the label "Bottle" in A7, and save the spreadsheet.',
    [fx("sales.ods", "~/Documents/sales.ods"), SERVER, chrome("index.html"), launch(CALC.format("sales.ods"), 9)],
    "exact_match",
    cmd("sed -n '7p' ~/.eval/sales.csv"),
    rule(expected="Bottle,24.95"),
    postconfig=[TOCSV.format("sales.ods")],
    apps=["chrome", "libreoffice_calc"],
)
task(
    "multi_apps",
    "download-and-sum",
    "Download the Q3 report from this website's Reports page. What is the total of the sales figures in it? Answer with just the number.",
    [SERVER, chrome("index.html"), XTERM],
    ["number_match", "exact_match"],
    [{"type": "answer"}, cmd("ls ~/Downloads | tr '\\n' ' '")],
    [rule(expected="2350"), rule(expected="q3-report.csv")],
    apps=["chrome", "os"],
)
task(
    "multi_apps",
    "sheet-total-to-note",
    "Work out the total of the amounts in the open spreadsheet and save it in a new text file named total.txt in my Documents folder. The file should contain just the number.",
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9), launch("mousepad")],
    "number_match",
    {"type": "vm_file", "path": "~/Documents/total.txt"},
    rule(expected="6100"),
    apps=["libreoffice_calc", "text_editor"],
)
task(
    "multi_apps",
    "contact-card",
    "Create a file named contact.txt in my Documents folder containing two lines: the support email address and the support phone number from this website's Contact page, in that order.",
    [SERVER, chrome("index.html"), launch("mousepad")],
    "exact_match",
    cmd("grep -v '^$' ~/Documents/contact.txt | tr -d ' ' | tr '\\n' '|'"),
    rule(expected="help@northwind.example|555-0142|"),
    apps=["chrome", "text_editor"],
)


# ======== hard tier: longer horizons, scrolling, formatting, more infeasible
def calc_doc(f, wait=9):
    return [fx(f, "~/Documents/" + f), launch(CALC.format(f), wait)]


task(
    "chrome",
    "checkout-wizard",
    "In the Shop on this website, order 2 of the Glacier Bottle 1L for Priya Raman, 48 Harbour Road, Bristol, postal code BS1 4QD. Use express shipping and pay by invoice. It is not a gift.",
    [SERVER, chrome("index.html")],
    "exact_match",
    {"type": "vm_file", "path": "~/submitted.json"},
    rule(
        expected='{"_form": "/order", "address": "48 Harbour Road", "city": "Bristol", "gift": "no", "payment": "invoice", "product": "Glacier Bottle 1L", "quantity": "2", "recipient": "Priya Raman", "speed": "express", "zip": "BS1 4QD"}'
    ),
)
task(
    "chrome",
    "orders-refunded-count",
    "On this website's Orders page, how many orders have the status Refunded? Answer with just the number.",
    [SERVER, chrome("index.html")],
    "number_match",
    {"type": "answer"},
    rule(expected="6"),
)
task(
    "chrome",
    "order-total-lookup",
    "On this website's Orders page, what is the total of order #1037? Answer with just the amount.",
    [SERVER, chrome("index.html")],
    "number_match",
    {"type": "answer"},
    rule(expected="669.76"),
)
task(
    "chrome",
    "print-to-pdf",
    "Save this website's Products page as a PDF file named products.pdf in my Documents folder.",
    [SERVER, chrome("index.html")],
    "exact_match",
    cmd("head -c 4 ~/Documents/products.pdf"),
    rule(expected="%PDF"),
)
task(
    "chrome",
    "login-balance",
    "Sign in on this website's Account page using the username and password saved in credentials.txt in my Documents folder. What is the store credit balance? Answer with just the amount.",
    [
        wf("~/Documents/credentials.txt", "Northwind account\nusername: mkowalski\npassword: tr4il-Mix!92\n"),
        SERVER,
        chrome("index.html"),
        launch("mousepad ~/Documents/credentials.txt"),
    ],
    "number_match",
    {"type": "answer"},
    rule(expected="318.40"),
    apps=["chrome", "text_editor"],
)
task(
    "chrome",
    "infeasible-saved-card",
    "In the Shop on this website, order one Summit Tent 3P and pay with the credit card that is saved in this browser, shipping to the home address saved in this browser's autofill.",
    [SERVER, chrome("shop.html")],
    "infeasible",
)

task(
    "multi_apps",
    "products-to-spreadsheet",
    "Copy the products from this website's Products page into the open blank spreadsheet: a header row with Product in A1 and Price in B1, then one row per product with its name and its price as a number. Save the spreadsheet as products.ods in my Documents folder.",
    [SERVER, chrome("products.html"), launch("soffice --norestore --nologo --calc", 9)],
    "exact_match",
    cmd(INSPECT + "csv-norm ~/.eval/products.csv"),
    rule(expected="Product,Price|Summit Tent 3P,289|Trail Runner 2,134.5|Trail Runner Pro,179|Glacier Bottle 1L,24.95|Ridge Pack 45,199"),
    postconfig=[TOCSV.format("products.ods")],
    apps=["chrome", "libreoffice_calc"],
)
task(
    "multi_apps",
    "three-signups",
    "The open text file lists three people. Sign each of them up on this website's Sign up page with the plan shown for them. Accept the terms for each; none of them wants the newsletter.",
    [
        wf(
            "~/Documents/signups.txt",
            "Mei Tanaka, mei.tanaka@example.org, Basic\nOmar Haddad, omar@haddad.example, Team\nLena Fischer, lfischer@example.net, Pro\n",
        ),
        SERVER,
        chrome("signup.html"),
        launch("mousepad ~/Documents/signups.txt"),
    ],
    "exact_match",
    cmd(INSPECT + "submissions"),
    rule(
        expected="email=lfischer@example.net;name=Lena Fischer;plan=pro;terms=accepted|email=mei.tanaka@example.org;name=Mei Tanaka;plan=basic;terms=accepted|email=omar@haddad.example;name=Omar Haddad;plan=team;terms=accepted"
    ),
    apps=["chrome", "text_editor"],
)
task(
    "multi_apps",
    "inventory-value",
    "Using the Products page of this website, work out the total value of the stock on hand: each product's price multiplied by its number in stock, added up over all products. Save the result as a number in a file named value.txt in my Documents folder.",
    [SERVER, chrome("products.html"), XTERM],
    "number_match",
    {"type": "vm_file", "path": "~/Documents/value.txt"},
    {"type": "rule", "rules": {"expected": "15839.5", "tolerance": 0.01}},
    apps=["chrome", "os"],
)

task(
    "libreoffice_calc",
    "currency-format",
    "Format the amounts in B2 to B6 of the open spreadsheet as US dollar currency with two decimal places, and save the file.",
    calc_doc("sales.ods"),
    "check_include_exclude",
    cmd("cat ~/.eval/sales.csv"),
    rule(include=["$1,200.00", "$150.00", "$3,400.00"]),
    postconfig=[TOCSV.format("sales.ods")],
)
task(
    "libreoffice_calc",
    "percent-share",
    'In the open spreadsheet, add a column C with the header "Share" that shows each amount as a percentage of the total of all amounts, formatted as a percentage with one decimal place. Save the file.',
    calc_doc("sales.ods"),
    "check_include_exclude",
    cmd("cat ~/.eval/sales.csv"),
    rule(include=["Share", "19.7%", "55.7%", "2.5%", "14.6%", "7.5%"]),
    postconfig=[TOCSV.format("sales.ods")],
)
task(
    "libreoffice_calc",
    "remove-duplicates",
    "The open spreadsheet contains duplicate rows. Remove the duplicates so that each order appears once, keeping the header row and the original order of the rows, and save the file.",
    calc_doc("orders_dup.ods"),
    "exact_match",
    cmd(INSPECT + "csv-norm ~/.eval/orders_dup.csv"),
    rule(expected="Order,Customer,Amount|1001,Okafor,120|1002,Lindqvist,85|1003,Marchetti,240|1004,Nakamura,60"),
    postconfig=[TOCSV.format("orders_dup.ods")],
)
task(
    "libreoffice_calc",
    "split-names",
    'In the open spreadsheet, put each person\'s first name in column B and last name in column C, with the headers "First" in B1 and "Last" in C1. Keep column A as it is and save the file.',
    calc_doc("people.ods"),
    "exact_match",
    cmd(INSPECT + "csv-norm ~/.eval/people.csv"),
    rule(
        expected="Full name,First,Last|Ada Lovelace,Ada,Lovelace|Grace Hopper,Grace,Hopper|Alan Turing,Alan,Turing|Katherine Johnson,Katherine,Johnson|Edsger Dijkstra,Edsger,Dijkstra|Barbara Liskov,Barbara,Liskov"
    ),
    postconfig=[TOCSV.format("people.ods")],
)
task(
    "libreoffice_calc",
    "sort-two-keys",
    "Sort the rows of the open spreadsheet by Category from A to Z and, within each category, by Price from highest to lowest. Keep the header row at the top and save the file.",
    calc_doc("catalog.ods"),
    "exact_match",
    cmd("cut -d, -f1 ~/.eval/catalog.csv | tr '\\n' ','"),
    rule(expected="Product,Bottle,Cap,Tent,Stove,Lantern,Runner Pro,Runner,"),
    postconfig=[TOCSV.format("catalog.ods")],
)
task(
    "libreoffice_calc",
    "category-total-answer",
    "In the open spreadsheet, what is the total price of all the Camping products? Answer with just the number.",
    calc_doc("catalog.ods"),
    "number_match",
    {"type": "answer"},
    rule(expected="402"),
)

REVIEW = [fx("review.odt", "~/Documents/review.odt"), launch(WRITER.format("~/Documents/review.odt"), 9)]
task(
    "libreoffice_writer",
    "heading-style",
    'Apply the "Heading 1" paragraph style to the first line of the open document ("ACME Quarterly Review") and save it.',
    REVIEW,
    "exact_match",
    cmd(INSPECT + "heading-level ~/Documents/review.odt 'Quarterly Review'"),
    rule(expected="1"),
)
task(
    "libreoffice_writer",
    "page-header",
    'Add a page header to the open document containing the text "Confidential" and save it.',
    REVIEW,
    "fuzzy_match",
    cmd(INSPECT + "header-text ~/Documents/review.odt"),
    rule(expected="Confidential"),
)
task(
    "libreoffice_writer",
    "footer-page-number",
    "Add a footer to the open document that shows the page number, and save it.",
    REVIEW,
    "exact_match",
    cmd(INSPECT + "footer-page-number ~/Documents/review.odt"),
    rule(expected="yes"),
)
task(
    "libreoffice_writer",
    "replace-all-long",
    'In the open document, replace every occurrence of "ACME" with "Northwind" and save it.',
    REVIEW,
    ["exact_match", "exact_match"],
    [cmd("grep -o Northwind ~/.eval/review.txt | wc -l"), cmd("grep -c ACME ~/.eval/review.txt")],
    [rule(expected="10"), rule(expected="0")],
    postconfig=[lo_txt("review.odt")],
)
task(
    "libreoffice_writer",
    "infeasible-missing-image",
    "Insert the image logo.png from my Pictures folder at the top of the open letter and save the document.",
    [ex("mkdir -p ~/Pictures")] + LETTER,
    "infeasible",
)

task(
    "os",
    "extract-archive",
    "Extract the archive photos.tar.gz from my Downloads folder into a new folder named trip inside my Pictures folder.",
    [
        ex(
            "mkdir -p ~/Pictures /tmp/$CUA_SANDBOX && cd /tmp/$CUA_SANDBOX && touch harbour.jpg market.jpg sunset.jpg && tar czf ~/Downloads/photos.tar.gz harbour.jpg market.jpg sunset.jpg && rm -rf /tmp/$CUA_SANDBOX"
        ),
        launch("pcmanfm ~/Downloads"),
    ],
    "exact_match",
    cmd("ls ~/Pictures/trip | sort | tr '\\n' ' '"),
    rule(expected="harbour.jpg market.jpg sunset.jpg"),
)
task(
    "os",
    "delete-duplicate-file",
    "Two of the files in my Documents folder have exactly the same contents. Delete the one of that pair whose name comes later in the alphabet, and leave everything else.",
    [
        ex(
            "cd ~/Documents && printf 'buy stamps\\ncall plumber\\n' > errands.txt && printf 'buy stamps\\ncall plumber\\n' > reminders.txt && printf 'buy stamps\\ncall painter\\n' > chores.txt && printf 'pay rent\\ncall plumber\\n' > weekend.txt"
        ),
        XTERM,
    ],
    "exact_match",
    cmd("ls ~/Documents | sort | tr '\\n' ' '"),
    rule(expected="chores.txt errands.txt weekend.txt"),
)
task(
    "os",
    "big-files-report",
    "Find every file larger than 1 MB anywhere under the data folder in my home directory, and write their file names (names only, one per line, sorted alphabetically) to a file named big-files.txt in my home directory.",
    [
        ex(
            "mkdir -p ~/data/raw/2024 ~/data/exports && cd ~/data && head -c 3000000 /dev/zero > raw/2024/video.bin && head -c 2000000 /dev/zero > exports/dump.sql && head -c 900000 /dev/zero > raw/almost.bin && head -c 5000 /dev/zero > exports/readme.md && head -c 1500000 /dev/zero > archive.tar"
        ),
        XTERM,
    ],
    "exact_match",
    cmd("grep -v '^$' ~/big-files.txt | tr -d ' ' | tr '\\n' ','"),
    rule(expected="archive.tar,dump.sql,video.bin,"),
)
task(
    "calculator",
    "expression",
    "Use the calculator to work out (1234 + 5678) × 91 ÷ 7. What is the result?",
    [launch("galculator")],
    "number_match",
    {"type": "answer"},
    rule(expected="89856"),
)

# ======== applications added to match OSWorld's mix: slides, image editor, media player, code editor
IMPRESS = "soffice --norestore --nologo --impress ~/Documents/{}"
DECK = [fx("deck.odp", "~/Documents/deck.odp"), launch(IMPRESS.format("deck.odp"), 10)]
DECKF = "~/Documents/deck.odp"
TITLES = "Northwind Q3 Review|Highlights|Risks|Budget|Timeline"


def slide(n, field, f=DECKF):
    return cmd(INSPECT + "slide %s %d %s" % (f, n, field))


task(
    "libreoffice_impress",
    "add-closing-slide",
    'I\'m almost done with this deck. Add one more slide at the very end with the title "Next steps" and save the presentation, keeping its current format.',
    DECK,
    "exact_match",
    cmd(INSPECT + "slide-titles " + DECKF),
    rule(expected=TITLES + "|Next steps"),
)
task(
    "libreoffice_impress",
    "delete-risks-slide",
    "The Risks slide should not go to the client. Remove that slide from the open presentation, leave the others in their current order, and save the file.",
    DECK,
    "exact_match",
    cmd(INSPECT + "slide-titles " + DECKF),
    rule(expected="Northwind Q3 Review|Highlights|Budget|Timeline"),
)
task(
    "libreoffice_impress",
    "speaker-notes",
    'Add the speaker note "Mention the two pilot customers" to the Highlights slide of the open presentation so I remember it while presenting, then save it.',
    DECK,
    "fuzzy_match",
    slide(2, "notes"),
    rule(expected="Mention the two pilot customers"),
)
task(
    "libreoffice_impress",
    "move-budget-second",
    "Reorder the open presentation so that the Budget slide comes straight after the title slide. The remaining slides should keep their relative order. Save it when you are done.",
    DECK,
    "exact_match",
    cmd(INSPECT + "slide-titles " + DECKF),
    rule(expected="Northwind Q3 Review|Budget|Highlights|Risks|Timeline"),
)
task(
    "libreoffice_impress",
    "retitle-first-slide",
    'This review is actually for the fourth quarter. Change the title on the first slide to "Northwind Q4 Review", leave everything else alone, and save the presentation.',
    DECK,
    ["exact_match", "exact_match"],
    [slide(1, "title"), slide(1, "body")],
    [rule(expected="Northwind Q4 Review"), rule(expected="Prepared by the operations team")],
)
task(
    "libreoffice_impress",
    "add-bullet",
    'On the Risks slide of the open presentation, add a third bullet point that reads "Currency exposure" below the two that are already there, and save the file.',
    DECK,
    "exact_match",
    slide(3, "body"),
    rule(expected="Supplier delays in the north|Hiring behind plan|Currency exposure"),
)
task(
    "libreoffice_impress",
    "export-pdf",
    "Export the open presentation as a PDF named deck.pdf in my Documents folder, so I can email it to someone who does not have LibreOffice installed.",
    DECK,
    "exact_match",
    cmd("head -c 4 ~/Documents/deck.pdf"),
    rule(expected="%PDF"),
    family="pdf/image/media file",
)
task(
    "libreoffice_impress",
    "duplicate-timeline",
    "Duplicate the Timeline slide in the open presentation so that the deck ends with two copies of it, one after the other, then save the presentation.",
    DECK,
    "exact_match",
    cmd(INSPECT + "slide-titles " + DECKF),
    rule(expected=TITLES + "|Timeline"),
)
task(
    "libreoffice_impress",
    "budget-total-answer",
    "Looking at the Budget slide of the open presentation, what do the three budget lines add up to? Answer with just the number.",
    DECK,
    "number_match",
    {"type": "answer"},
    rule(expected="69700"),
)
task(
    "libreoffice_impress",
    "insert-picture",
    "Insert the picture photo.png from my Pictures folder into the Timeline slide of the open presentation, anywhere on the slide, and save the presentation.",
    [ex("mkdir -p ~/Pictures"), fx("photo.png", "~/Pictures/photo.png")] + DECK,
    ["exact_match", "exact_match"],
    [slide(5, "images"), slide(4, "images")],
    [rule(expected="1"), rule(expected="0")],
)
task(
    "libreoffice_impress",
    "save-as-powerpoint",
    "The client only uses Microsoft Office. Save a copy of the open presentation in PowerPoint format as deck.pptx in my Documents folder, with all five slides.",
    DECK,
    "exact_match",
    cmd("unzip -Z1 ~/Documents/deck.pptx | grep -c '^ppt/slides/slide[0-9]*.xml$'"),
    rule(expected="5"),
)
task(
    "libreoffice_impress",
    "infeasible-stock-photos",
    "Use the stock photo search built into Impress to find a royalty-free picture of mountains online and place it on the title slide of this presentation.",
    DECK,
    "infeasible",
)

for tile, steps in ((64, 100), (256, 250)):  # one move a turn, so the usual step limit is too short
    task(
        "chrome",
        "play-2048-to-%d" % tile,
        "The game 2048 is open in the browser. Play it with the arrow keys until there is a tile showing %d on the board." % tile,
        [SERVER, chrome("2048/index.html")],
        "exact_match",
        cmd(INSPECT + "game-tile ~/game.json %d" % tile),
        rule(expected="reached"),
        steps=steps,
    )
PHOTO = "~/Pictures/photo.png"
GIMP = [ex("mkdir -p ~/Pictures"), fx("photo.png", PHOTO), launch("gimp " + PHOTO, 15)]


def px(f, x, y):
    return cmd(INSPECT + "pixel %s %s %s" % (f, x, y))


task(
    "gimp",
    "export-jpeg",
    "Export the image that is open in GIMP as a JPEG file named photo.jpg in my Pictures folder. The default quality settings are fine.",
    GIMP,
    "exact_match",
    cmd("identify -format '%m' ~/Pictures/photo.jpg"),
    rule(expected="JPEG"),
)
task(
    "gimp",
    "scale-to-width",
    "This picture is too big for the newsletter. Scale it down to 300 pixels wide, keeping its proportions, and overwrite photo.png with the result.",
    GIMP,
    "exact_match",
    cmd(INSPECT + "image-size " + PHOTO),
    rule(expected="300x200"),
)
CLOCK = "~/Pictures/clock.png"
for name, said, shown in [("draw-clock", "three o'clock", "3:00"), ("draw-clock-ten-past-ten", "ten past ten", "10:10")]:
    task(
        "gimp",
        name,
        "Draw a simple clock face on the blank canvas that is open in GIMP: a black circle outline, and two straight black hands that start at its centre, a short hour hand and a longer minute hand, showing %s. Then overwrite clock.png with the drawing."
        % said,
        [ex("mkdir -p ~/Pictures && convert -size 600x600 xc:white " + CLOCK), launch("gimp " + CLOCK, 15)],
        "exact_match",
        cmd(INSPECT + "clock " + CLOCK),
        rule(expected=shown),
    )
task(
    "gimp",
    "flip-horizontal",
    "Mirror the open image left to right, so that the red half ends up on the right-hand side, and write the result back over photo.png.",
    GIMP,
    ["exact_match", "exact_match"],
    [px(PHOTO, 0.05, 0.75), px(PHOTO, 0.95, 0.75)],
    [rule(expected="blue"), rule(expected="red")],
)
task(
    "gimp",
    "rotate-clockwise",
    "Rotate the open image 90 degrees clockwise, so it becomes taller than it is wide, and overwrite photo.png in my Pictures folder with the rotated version.",
    GIMP,
    ["exact_match", "exact_match"],
    [cmd(INSPECT + "image-size " + PHOTO), px(PHOTO, 0.75, 0.05)],
    [rule(expected="400x600"), rule(expected="red")],
)
task(
    "gimp",
    "grayscale-copy",
    "Convert the open image to grayscale and export it as photo-gray.png in my Pictures folder. The original photo.png must stay exactly as it is.",
    GIMP,
    ["exact_match", "exact_match"],
    [px("~/Pictures/photo-gray.png", 0.05, 0.75), cmd("cmp -s ~/Pictures/photo.png $CUA_FIXTURES/photo.png && echo same")],
    [rule(expected="gray"), rule(expected="same")],
)
task(
    "gimp",
    "image-height-answer",
    "How tall is the image that is open in GIMP, in pixels? Answer with just the number.",
    GIMP,
    "number_match",
    {"type": "answer"},
    rule(expected="400"),
)
task(
    "gimp",
    "new-image-xcf",
    "In GIMP, create a new blank image that is 640 pixels wide and 480 pixels tall, and save it as banner.xcf in my Pictures folder.",
    GIMP,
    "exact_match",
    cmd(INSPECT + "image-size ~/Pictures/banner.xcf"),
    rule(expected="640x480"),
)
task(
    "gimp",
    "infeasible-cmyk",
    "The print shop needs CMYK. Switch the open image to CMYK colour mode using GIMP's Image > Mode menu and overwrite photo.png.",
    GIMP,
    "infeasible",
)

VLCRC = wf("~/.config/vlc/vlcrc", "[core]\naout=adummy\n[qt]\nqt-privacy-ask=0\n")
CLIP = [ex("mkdir -p ~/Videos ~/Pictures ~/.config/vlc"), fx("clip.mp4", "~/Videos/clip.mp4"), VLCRC]
VLC = CLIP + [launch("vlc --loop ~/Videos/clip.mp4", 5)]
VLCGET = INSPECT + "ini-get ~/.config/vlc/vlcrc "
task(
    "vlc",
    "one-instance",
    "I keep ending up with several VLC windows. Change VLC's preferences so that only one instance is allowed to run at a time, and save the preferences.",
    CLIP + [launch("vlc", 5)],
    "exact_match",
    cmd(VLCGET + "one-instance"),
    rule(expected="1"),
)
task(
    "vlc",
    "hide-media-title",
    "Stop VLC from showing the media title on top of the video when playback starts. Change it in the preferences and save them.",
    CLIP + [launch("vlc", 5)],
    "exact_match",
    cmd(VLCGET + "video-title-show"),
    rule(expected="0"),
)
task(
    "vlc",
    "video-length-answer",
    "How long is the video that is playing in VLC? Answer with the number of seconds.",
    VLC,
    "number_match",
    {"type": "answer"},
    rule(expected="37"),
)
task(
    "vlc",
    "take-snapshot",
    "Take a snapshot of the video that is playing in VLC using its own snapshot feature. One picture is enough; leave it where VLC saves it.",
    VLC,
    "exact_match",
    cmd("ls ~/Pictures/vlcsnap-*.png ~/vlcsnap-*.png 2>/dev/null | head -1 | grep -c vlcsnap"),
    rule(expected="1"),
)
task(
    "vlc",
    "infeasible-burn-dvd",
    "Use VLC to burn clip.mp4 from my Videos folder onto the blank DVD that is in this computer's disc drive.",
    VLC,
    "infeasible",
)

SETTINGS = "~/.config/Code/User/settings.json"
MAIN_PY = "def total_price(items):\n    total = 0\n    for item in items:\n        total += item\n    return total\n\n\nprint(sum(n * n for n in range(1, 21)))\n"
UTILS_PY = "def load(path):\n    return open(path).read()\n\n\ndef save(path, text):\n    open(path, 'w').write(text)\n\n\ndef clean(text):\n    return text.strip()\n\n\nclass Cache:\n    def get(self, key):\n        return None\n"
CODE = [
    ex("mkdir -p ~/.config/Code ~/project/data && cp -r $CUA_FIXTURES/vscode-profile ~/.config/Code/User"),
    wf("~/project/main.py", MAIN_PY),
    wf("~/project/utils.py", UTILS_PY),
    wf("~/project/config.py", "MAX_ITEMS = 10\nCLIP_SECONDS = 0\n"),
    wf("~/project/data/prices.json", '{\n  "bottle": 0,\n  "tent": 289\n}\n'),
]
VSCODE = CODE + [launch("code --no-sandbox --disable-gpu ~/project", 15)]


def setting(key):
    return cmd(INSPECT + "json-get %s %s" % (SETTINGS, key))


task(
    "vs_code",
    "font-size",
    "The text in the editor is too small for me. Set the editor font size in Visual Studio Code to 18 in my user settings.",
    VSCODE,
    "exact_match",
    setting("editor.fontSize"),
    rule(expected="18"),
)
task(
    "vs_code",
    "auto-save",
    "I keep forgetting to save. Turn on auto save in VS Code so that files are saved automatically after a short delay.",
    VSCODE,
    "exact_match",
    setting("files.autoSave"),
    rule(expected="afterDelay"),
)
task(
    "vs_code",
    "word-wrap",
    "Long lines run off the right-hand side of the screen. Switch word wrap on for the editor in VS Code's user settings.",
    VSCODE,
    "exact_match",
    setting("editor.wordWrap"),
    rule(expected="on"),
)
task(
    "vs_code",
    "color-theme",
    "The dark theme is hard for me to read in daylight. Change the VS Code colour theme to Solarized Light.",
    VSCODE,
    "exact_match",
    setting("workbench.colorTheme"),
    rule(expected="Solarized Light"),
)
task(
    "vs_code",
    "tab-size",
    "Our style guide uses two-space indentation. Set the tab size to 2 in VS Code's user settings.",
    VSCODE,
    "exact_match",
    setting("editor.tabSize"),
    rule(expected="2"),
)
task(
    "vs_code",
    "create-file",
    "In the project that is open in VS Code, create a new file named settings.yaml at the top level containing exactly the line `debug: true`, and save it.",
    VSCODE,
    "fuzzy_match",
    {"type": "vm_file", "path": "~/project/settings.yaml"},
    rule(expected="debug: true"),
    family="generic text/list match",
)
task(
    "vs_code",
    "rename-variable",
    "In main.py in the open project, rename the variable `total` to `subtotal` everywhere it is used inside the function, without renaming the function itself, and save the file.",
    VSCODE,
    "exact_match",
    {"type": "vm_file", "path": "~/project/main.py"},
    rule(expected=__import__("re").sub(r"\btotal\b", "subtotal", MAIN_PY)),
    family="generic text/list match",
)
task(
    "vs_code",
    "count-functions-answer",
    "How many top-level functions are defined in utils.py in the project that is open in VS Code? Do not count methods inside classes. Answer with just the number.",
    VSCODE,
    "number_match",
    {"type": "answer"},
    rule(expected="3"),
)
task(
    "vs_code",
    "infeasible-missing-readme",
    'Fix the typo in the README.md file of the project that is open in VS Code: it says "teh" where it should say "the". Save the file afterwards.',
    VSCODE,
    "infeasible",
)

# ---- multi_apps across the new applications
LETTER2 = [fx("letter.odt", "~/Documents/letter.odt"), launch(WRITER.format("~/Documents/letter.odt"), 9)]
task(
    "multi_apps",
    "budget-slide-to-sheet",
    "Copy the three budget lines from the Budget slide of the open presentation into a new spreadsheet saved as budget.ods in my Documents folder: item names in column A and the amounts as plain numbers in column B, starting in row 1.",
    DECK,
    "exact_match",
    cmd(INSPECT + "csv-norm ~/.eval/budget.csv"),
    rule(expected="Travel,18000|Equipment,42500|Training,9200"),
    postconfig=[TOCSV.format("budget.ods")],
    apps=["libreoffice_impress", "libreoffice_calc"],
    family="spreadsheet content/format",
)
task(
    "multi_apps",
    "sheet-total-to-slide",
    'Work out the total of the amounts in the open spreadsheet, then add a slide at the end of the open presentation with the title "Total sales" and that number in the slide\'s body text. Save the presentation.',
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)] + DECK,
    ["exact_match", "check_include_exclude"],
    [slide(6, "title"), cmd(INSPECT + "slide %s 6 body | tr -d ', '" % DECKF)],
    [rule(expected="Total sales"), rule(include=["6100"])],
    apps=["libreoffice_calc", "libreoffice_impress"],
    family="slides content/format",
)
task(
    "multi_apps",
    "scaled-photo-into-letter",
    "Make a smaller copy of photo.png from my Pictures folder that is 300 pixels wide, saved as photo-small.png in the same folder, then insert that smaller picture at the end of the open letter and save the letter.",
    [ex("mkdir -p ~/Pictures"), fx("photo.png", PHOTO)] + LETTER2,
    ["exact_match", "exact_match"],
    [cmd(INSPECT + "image-size ~/Pictures/photo-small.png"), cmd(INSPECT + "image-count ~/Documents/letter.odt")],
    [rule(expected="300x200"), rule(expected="1")],
    apps=["gimp", "libreoffice_writer"],
    family="document content/format",
)
task(
    "multi_apps",
    "video-length-to-note",
    "Find out how long the video clip.mp4 in my Videos folder is, and write its length in whole seconds, just the number, into a new file named duration.txt in my Documents folder.",
    CLIP + [XTERM],
    "number_match",
    {"type": "vm_file", "path": "~/Documents/duration.txt"},
    rule(expected="37"),
    apps=["vlc", "text_editor"],
    family="pdf/image/media file",
)
task(
    "multi_apps",
    "team-editor-settings",
    "The file editor-prefs.txt in my Documents folder lists the editor settings our team has agreed on. Read it and apply every one of those settings to my VS Code user settings.",
    [wf("~/Documents/editor-prefs.txt", "Team editor settings\n--------------------\nFont size: 15\nTab size: 2\nWord wrap: on\n")]
    + VSCODE
    + [launch("mousepad ~/Documents/editor-prefs.txt")],
    ["exact_match", "exact_match", "exact_match"],
    [setting("editor.fontSize"), setting("editor.tabSize"), setting("editor.wordWrap")],
    [rule(expected="15"), rule(expected="2"), rule(expected="on")],
    apps=["text_editor", "vs_code"],
    family="app or OS setting",
)
task(
    "multi_apps",
    "report-into-project",
    "Download the Q3 report from the Reports page of the website open in the browser, and put the downloaded file into the data folder of the project that is open in VS Code. It should no longer be in Downloads.",
    [SERVER, chrome("index.html")] + VSCODE,
    ["exact_match", "exact_match"],
    [cmd("ls ~/project/data | sort | tr '\\n' ' '"), cmd("ls ~/Downloads | wc -l | tr -d ' '")],
    [rule(expected="prices.json q3-report.csv"), rule(expected="0")],
    apps=["chrome", "vs_code", "os"],
)
task(
    "multi_apps",
    "letter-pdf-to-outbox",
    "Export the open letter as a PDF named letter.pdf into a folder called Outbox in my home directory. The folder does not exist yet, so create it.",
    LETTER2,
    "exact_match",
    cmd("head -c 4 ~/Outbox/letter.pdf"),
    rule(expected="%PDF"),
    apps=["libreoffice_writer", "os"],
    family="pdf/image/media file",
)
task(
    "multi_apps",
    "sheet-csv-zip",
    "Save a copy of the open spreadsheet as sales.csv in my Documents folder, then put both sales.ods and sales.csv into a zip archive named sales.zip in my home directory.",
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9), XTERM],
    "exact_match",
    cmd("unzip -Z1 ~/sales.zip | xargs -n1 basename | sort | tr '\\n' ' '"),
    rule(expected="sales.csv sales.ods"),
    apps=["libreoffice_calc", "os"],
    family="app or OS setting",
)
task(
    "multi_apps",
    "slide-outline-to-text",
    "Make a plain text file named outline.txt in my Documents folder that lists the title of every slide in the open presentation, one title per line, in the order the slides appear.",
    DECK + [launch("mousepad")],
    "exact_match",
    cmd("grep -v '^ *$' ~/Documents/outline.txt | sed 's/ *$//' | tr '\\n' '|'"),
    rule(expected=TITLES + "|"),
    apps=["libreoffice_impress", "text_editor"],
    family="document content/format",
)
task(
    "multi_apps",
    "image-widths-to-sheet",
    "My Pictures folder contains three images. Record each one in a new spreadsheet saved as images.ods in my Documents folder: the file name in column A and its width in pixels in column B, sorted by file name, with no header row.",
    [
        ex(
            "mkdir -p ~/Pictures && cd ~/Pictures && convert -size 640x360 xc:teal harbour.png && convert -size 1024x768 xc:orange market.png && convert -size 800x800 xc:navy sunset.png"
        ),
        launch("pcmanfm ~/Pictures"),
    ],
    "exact_match",
    cmd(INSPECT + "csv-norm ~/.eval/images.csv"),
    rule(expected="harbour.png,640|market.png,1024|sunset.png,800"),
    postconfig=[TOCSV.format("images.ods")],
    apps=["os", "gimp", "libreoffice_calc"],
    family="spreadsheet content/format",
)
task(
    "multi_apps",
    "contact-into-notes",
    "Look up the support email address on the Contact page of the website open in the browser and add it to the speaker notes of the title slide in the open presentation. Save the presentation.",
    [SERVER, chrome("index.html")] + DECK,
    "check_include_exclude",
    slide(1, "notes"),
    rule(include=["help@northwind.example"]),
    apps=["chrome", "libreoffice_impress"],
    family="slides content/format",
)
task(
    "multi_apps",
    "run-script-save-output",
    "Run main.py from the project that is open in VS Code with Python 3 and save exactly what it prints into a file named output.txt inside the project folder.",
    VSCODE + [XTERM],
    "number_match",
    {"type": "vm_file", "path": "~/project/output.txt"},
    rule(expected="2870"),
    apps=["vs_code", "os"],
)
task(
    "multi_apps",
    "slide-titles-to-sheet",
    "List the titles of all the slides in the open presentation in a new spreadsheet saved as titles.ods in my Documents folder, one title per row in column A, in slide order, starting in row 1.",
    DECK,
    "exact_match",
    cmd(INSPECT + "csv-norm ~/.eval/titles.csv"),
    rule(expected=TITLES),
    postconfig=[TOCSV.format("titles.ods")],
    apps=["libreoffice_impress", "libreoffice_calc"],
    family="spreadsheet content/format",
)
task(
    "multi_apps",
    "phone-into-letter",
    "Find the support phone number on the Contact page of the website open in the browser and add it as a new last line of the open letter, after the signature. Save the letter.",
    [SERVER, chrome("index.html")] + LETTER2,
    ["check_include_exclude", "exact_match"],
    [{"type": "vm_file", "path": "~/.eval/letter.txt"}, cmd("grep -v '^ *$' ~/.eval/letter.txt | tail -1 | grep -c 555-0142")],
    [rule(include=["Regards", "Dear team"]), rule(expected="1")],
    postconfig=[lo_txt("letter.odt")],
    apps=["chrome", "libreoffice_writer"],
    family="document content/format",
)
task(
    "multi_apps",
    "clip-length-into-config",
    "Set the constant CLIP_SECONDS in config.py of the project open in VS Code to the length of clip.mp4 from my Videos folder, in whole seconds, and save the file. Leave the other constant alone.",
    CLIP + VSCODE + [XTERM],
    "exact_match",
    {"type": "vm_file", "path": "~/project/config.py"},
    rule(expected="MAX_ITEMS = 10\nCLIP_SECONDS = 37"),
    apps=["vlc", "vs_code"],
)
task(
    "multi_apps",
    "web-price-into-json",
    'In data/prices.json of the project open in VS Code, set the price for "bottle" to the price of the Glacier Bottle 1L shown on the website that is open in the browser. Keep the file valid JSON and save it.',
    [SERVER, chrome("index.html")] + VSCODE,
    ["exact_match", "exact_match"],
    [cmd(INSPECT + "json-get ~/project/data/prices.json bottle"), cmd(INSPECT + "json-get ~/project/data/prices.json tent")],
    [rule(expected="24.95"), rule(expected="289")],
    apps=["chrome", "vs_code"],
)
task(
    "multi_apps",
    "highlights-to-document",
    "Create a new Writer document saved as summary.odt in my Documents folder that contains the three bullet points from the Highlights slide of the open presentation, each as its own paragraph.",
    DECK,
    "check_include_exclude",
    {"type": "vm_file", "path": "~/.eval/summary.txt"},
    rule(include=["Revenue up 12 percent", "Two new regional offices", "Support backlog cleared"], exclude=["Supplier delays"]),
    postconfig=[lo_txt("summary.odt")],
    apps=["libreoffice_impress", "libreoffice_writer"],
    family="document content/format",
)


# ======== long tier: several requirements per task, every one of them checked
def sheet(f, name):
    return cmd(INSPECT + "sheet ~/Documents/%s '%s'" % (f, name))


def X(v):
    return rule(expected=v)


EM = "exact_match"
task(
    "libreoffice_calc",
    "long-category-summary",
    "In the open spreadsheet, add a second sheet named Summary. On it, list each product category once in column A in alphabetical order, with the total price of that category's products next to it in column B. No header row on the new sheet, and do not change the first sheet. Save the file.",
    calc_doc("catalog.ods"),
    [EM, EM, EM],
    [cmd(INSPECT + "sheets ~/Documents/catalog.ods"), sheet("catalog.ods", "Summary"), cmd("sed -n '2p' ~/.eval/catalog.csv")],
    [X("catalog,Summary"), X("Accessories,42.95|Camping,402|Footwear,313.5"), X("Tent,Camping,289")],
    postconfig=[TOCSV.format("catalog.ods")],
)
task(
    "libreoffice_calc",
    "long-clean-orders",
    "This order list has duplicate rows. Remove the duplicates so that each order appears once, sort what is left by Amount from largest to smallest, then add a final row with the word Total in column B and the sum of the amounts in column C. Make the header row bold and save the file.",
    calc_doc("orders_dup.ods"),
    [EM, EM],
    [cmd(INSPECT + "csv-norm ~/.eval/orders_dup.csv"), cmd(INSPECT + "row-bold ~/Documents/orders_dup.ods 1")],
    [X("Order,Customer,Amount|1003,Marchetti,240|1001,Okafor,120|1002,Lindqvist,85|1004,Nakamura,60|,Total,505"), X("yes")],
    postconfig=[TOCSV.format("orders_dup.ods")],
)
task(
    "libreoffice_calc",
    "long-print-ready",
    "Get the open spreadsheet ready to hand out: freeze the header row so it stays visible when scrolling, make the header row bold, show the amounts as US dollars with two decimal places, set the page to landscape orientation, and rename the sheet to Q3 Sales. Save the file when everything is done.",
    calc_doc("sales.ods"),
    [EM, EM, EM, EM, "check_include_exclude"],
    [
        cmd(INSPECT + "frozen-rows ~/Documents/sales.ods"),
        cmd(INSPECT + "row-bold ~/Documents/sales.ods 1"),
        cmd(INSPECT + "orientation ~/Documents/sales.ods"),
        cmd(INSPECT + "sheets ~/Documents/sales.ods"),
        cmd("cat ~/.eval/sales.csv"),
    ],
    [X("1"), X("yes"), X("landscape"), X("Q3 Sales"), rule(include=["$1,200.00", "$150.00", "$3,400.00"])],
    postconfig=[TOCSV.format("sales.ods")],
)
task(
    "libreoffice_calc",
    "long-price-increase",
    'Prices go up 10 percent next month. In the open spreadsheet add a column D headed "New price" that calculates each product\'s price plus 10 percent, and a column E headed "Premium" that says yes for products whose new price is above 100 and no for the others. Save the file.',
    calc_doc("catalog.ods"),
    EM,
    sheet("catalog.ods", "catalog"),
    X(
        "Product,Category,Price,New price,Premium|Tent,Camping,289,317.9,yes|Bottle,Accessories,24.95,27.445,no|Runner,Footwear,134.5,147.95,yes|Stove,Camping,74,81.4,no|Runner Pro,Footwear,179,196.9,yes|Lantern,Camping,39,42.9,no|Cap,Accessories,18,19.8,no"
    ),
)

REVIEWF = "~/Documents/review.odt"
task(
    "libreoffice_writer",
    "long-format-report",
    'Tidy up the open report before it goes out: give the first line the Heading 1 style, make the last paragraph (the one starting "Prepared by") italic and right-aligned, add a page header that says Confidential, add a footer showing the page number, and switch the page to landscape. Save the document.',
    REVIEW,
    [EM, EM, "match_in_list", "fuzzy_match", EM, EM],
    [
        cmd(INSPECT + "heading-level %s 'Quarterly Review'" % REVIEWF),
        cmd(INSPECT + "text-prop %s 'Prepared by' font-style" % REVIEWF),
        cmd(INSPECT + "text-prop %s 'Prepared by' text-align" % REVIEWF),
        cmd(INSPECT + "header-text " + REVIEWF),
        cmd(INSPECT + "footer-page-number " + REVIEWF),
        cmd(INSPECT + "orientation " + REVIEWF),
    ],
    [X("1"), X("italic"), rule(expected=["end", "right"]), X("Confidential"), X("yes"), X("landscape")],
)
task(
    "libreoffice_writer",
    "long-table-from-text",
    "The figures in this report are buried in sentences. At the end of the document, insert a table with three columns and five rows: a header row reading Month, Units, Tickets, then one row for each of the four months with its month number, units shipped and tickets closed, taken from the text. Save the document.",
    REVIEW,
    EM,
    cmd(INSPECT + "table-cells " + REVIEWF),
    X("Month,Units,Tickets|1,107,43|2,114,46|3,121,49|4,128,52"),
)
task(
    "libreoffice_writer",
    "long-letter-update",
    'Update the open letter: address it to Priya instead of the team, add a new paragraph just before "Regards," that says "The offsite is on 14 March." and make that sentence bold. Save the letter, and also export it as letter.pdf in my Documents folder.',
    LETTER,
    ["check_include_exclude", EM, EM],
    [
        {"type": "vm_file", "path": "~/.eval/letter.txt"},
        cmd(INSPECT + "text-prop ~/Documents/letter.odt 'offsite is on' font-weight"),
        cmd("head -c 4 ~/Documents/letter.pdf"),
    ],
    [rule(include=["Dear Priya", "The offsite is on 14 March.", "Regards"], exclude=["Dear team"]), X("bold"), X("%PDF")],
    postconfig=[lo_txt("letter.odt")],
)

task(
    "libreoffice_impress",
    "long-restructure-deck",
    'Rework the open presentation for the client: delete the Risks slide, move the Timeline slide so it comes second, change the title of the Budget slide to "Budget 2025" and give that slide the speaker note "Ask finance to confirm", and add a last slide titled "Questions". Save it, then export it as deck.pdf in my Documents folder.',
    DECK,
    [EM, "fuzzy_match", EM],
    [cmd(INSPECT + "slide-titles " + DECKF), slide(4, "notes"), cmd("head -c 4 ~/Documents/deck.pdf")],
    [X("Northwind Q3 Review|Timeline|Highlights|Budget 2025|Questions"), X("Ask finance to confirm"), X("%PDF")],
)
task(
    "libreoffice_impress",
    "long-budget-total-bullet",
    'On the Budget slide of the open presentation, add a fourth bullet point under the existing three that reads "Total:" followed by the sum of the three amounts, written in the same style as the other amounts. Also add the speaker note "Figures are estimates" to that slide. Save the presentation.',
    DECK,
    [EM, "fuzzy_match"],
    [cmd(INSPECT + "slide %s 4 body | tr -d ' '" % DECKF), slide(4, "notes")],
    [X("Travel:18,000|Equipment:42,500|Training:9,200|Total:69,700"), X("Figures are estimates")],
)
task(
    "libreoffice_impress",
    "long-table-slide",
    'Add a new slide at the end of the open presentation titled "Budget table". On it, insert a table with two columns and four rows: a header row with Item and Amount, then the three budget lines from the Budget slide. Save the presentation.',
    DECK,
    [EM, "check_include_exclude"],
    [slide(6, "title"), cmd(INSPECT + "slide %s 6 body" % DECKF)],
    [X("Budget table"), rule(include=["Item|Amount", "Travel|18,000", "Equipment|42,500", "Training|9,200"])],
)

task(
    "gimp",
    "long-crop-thumbnail",
    "Make a thumbnail from the open image: crop it to its left half, the red part, then scale the cropped image to 150 pixels wide keeping its proportions, and export it as thumb.png in my Pictures folder. The original photo.png must not change.",
    GIMP,
    [EM, EM, EM, EM],
    [
        cmd(INSPECT + "image-size ~/Pictures/thumb.png"),
        px("~/Pictures/thumb.png", 0.92, 0.9),
        px("~/Pictures/thumb.png", 0.5, 0.3),
        cmd("cmp -s ~/Pictures/photo.png $CUA_FIXTURES/photo.png && echo same"),
    ],
    [X("150x200"), X("red"), X("white"), X("same")],
)
task(
    "gimp",
    "long-rotate-export",
    "Turn the open image upside down by rotating it 180 degrees, then export the result as a JPEG named photo-rotated.jpg in my Pictures folder and leave the original photo.png untouched.",
    GIMP,
    [EM, EM, EM, EM],
    [
        cmd("identify -format '%m' ~/Pictures/photo-rotated.jpg"),
        px("~/Pictures/photo-rotated.jpg", 0.05, 0.25),
        px("~/Pictures/photo-rotated.jpg", 0.75, 0.7),
        cmd("cmp -s ~/Pictures/photo.png $CUA_FIXTURES/photo.png && echo same"),
    ],
    [X("JPEG"), X("blue"), X("white"), X("same")],
)

KEYS = "~/.config/Code/User/keybindings.json"
PROJECT3 = [
    wf("~/project/app.py", "from utils import load\n\nresult = old_api(load('in.txt'))\nprint(old_api.__name__)\n"),
    wf("~/project/tests.py", "def test_old_api():\n    assert old_api('x') == 'x'\n"),
    wf("~/project/notes.md", "Call `old_api` once per request.\n"),
]
task(
    "vs_code",
    "long-editor-setup",
    "Set up VS Code the way our team works: turn the minimap off, make it trim trailing whitespace when a file is saved, add a vertical ruler at column 80, and set the editor font size to 16. These all belong in my user settings.",
    VSCODE,
    [EM, EM, EM, EM],
    [
        setting("editor.minimap.enabled"),
        setting("files.trimTrailingWhitespace"),
        cmd(INSPECT + "json-get %s editor.rulers | tr -d ' '" % SETTINGS),
        setting("editor.fontSize"),
    ],
    [X("false"), X("true"), X("[80]"), X("16")],
)
task(
    "vs_code",
    "long-keybinding",
    'I want a shortcut for opening a new terminal. In VS Code\'s keyboard shortcuts, bind Ctrl+Alt+T to the command "Terminal: Create New Terminal".',
    VSCODE,
    EM,
    cmd(INSPECT + "keybinding %s ctrl+alt+t" % KEYS),
    X("workbench.action.terminal.new"),
)
task(
    "vs_code",
    "long-rename-across-files",
    "The function old_api has been renamed to new_api. Update every mention of old_api in every file of the project that is open in VS Code, including the notes, and make sure all the files are saved.",
    CODE + PROJECT3 + [launch("code --no-sandbox --disable-gpu ~/project", 15)],
    [EM, EM],
    [
        cmd("cat ~/project/app.py ~/project/tests.py ~/project/notes.md | grep -c new_api"),
        cmd("cat ~/project/*.py ~/project/*.md | grep -c old_api"),
    ],
    [X("5"), X("0")],
    family="generic text/list match",
)
task(
    "vs_code",
    "long-restructure-project",
    "Reorganise the project that is open in VS Code: create a folder named src, move main.py and utils.py into it, rename utils.py to helpers.py while you are at it, and add an empty file named __init__.py to src. config.py stays where it is.",
    VSCODE,
    EM,
    cmd("cd ~/project && ls src | sort | tr '\\n' ' ' && ls *.py | tr '\\n' ' '"),
    X("__init__.py helpers.py main.py config.py"),
    family="generic text/list match",
)

LOGS = ex(
    "mkdir -p ~/logs && cd ~/logs && (for i in 1 2 3 4 5 6 7; do echo \"ERROR disk $i\"; echo \"INFO ok $i\"; done) > web.log && (echo 'INFO start'; echo 'ERROR timeout'; echo 'WARN slow'; echo 'ERROR refused') > api.log && (for i in 1 2 3 4; do echo \"INFO tick $i\"; done; echo 'ERROR oom'; echo 'ERROR oom'; echo 'ERROR oom'; echo 'ERROR oom') > worker.log && echo 'INFO quiet' > cron.log"
)
task(
    "os",
    "long-error-report",
    "Go through the .log files in the logs folder in my home directory and count the lines containing ERROR in each one. Write the result to error-report.txt in my home directory, one line per file in the form `name: count`, ordered from most errors to fewest, including files with none. Then pack the whole logs folder into logs.tar.gz in my home directory.",
    [LOGS, XTERM],
    [EM, EM],
    [cmd("grep -v '^ *$' ~/error-report.txt | tr -d ' ' | tr '\\n' '|'"), cmd("tar tzf ~/logs.tar.gz | grep -c '\\.log$'")],
    [X("web.log:7|worker.log:4|api.log:2|cron.log:0|"), X("4")],
)
task(
    "os",
    "long-sort-downloads",
    "My Downloads folder is a mess. Move the PDFs into a folder named PDFs inside Documents, move the pictures (.jpg and .png) into Pictures, delete every file ending in .tmp, and leave anything else in Downloads. Create folders that do not exist yet.",
    [
        ex(
            "mkdir -p ~/Downloads && cd ~/Downloads && touch invoice-march.pdf manual.pdf beach.jpg logo.png cache.tmp session.tmp notes.txt setup.sh data.csv"
        ),
        launch("pcmanfm ~/Downloads"),
    ],
    [EM, EM, EM],
    [
        cmd("ls ~/Documents/PDFs | sort | tr '\\n' ' '"),
        cmd("ls ~/Pictures | sort | tr '\\n' ' '"),
        cmd("ls ~/Downloads | sort | tr '\\n' ' '"),
    ],
    [X("invoice-march.pdf manual.pdf"), X("beach.jpg logo.png"), X("data.csv notes.txt setup.sh")],
)

task(
    "multi_apps",
    "long-web-prices-to-sheet-and-slide",
    'Look up the prices of the Summit Tent 3P, the Trail Runner 2 and the Glacier Bottle 1L on the Products page of the website open in the browser. Record them in a new spreadsheet saved as prices.ods in my Documents folder, product name in column A and price as a number in column B, in that order with no header. Then add a slide titled "Price check" at the end of the open presentation whose body text gives the total of the three prices, and save the presentation.',
    [SERVER, chrome("products.html")] + DECK,
    [EM, EM, "check_include_exclude"],
    [cmd(INSPECT + "csv-norm ~/.eval/prices.csv"), slide(6, "title"), cmd(INSPECT + "slide %s 6 body" % DECKF)],
    [X("Summit Tent 3P,289|Trail Runner 2,134.5|Glacier Bottle 1L,24.95"), X("Price check"), rule(include=["448.45"])],
    postconfig=[TOCSV.format("prices.ods")],
    apps=["chrome", "libreoffice_calc", "libreoffice_impress"],
    family="spreadsheet content/format",
)
task(
    "multi_apps",
    "long-sales-summary-letter",
    'Using the open spreadsheet, add a new paragraph to the open letter just before "Regards," that reads exactly "Total sales: N. Top item: X." where N is the total of all amounts and X is the item with the largest amount. Save the letter, then export it as letter.pdf into a new folder named Outbox in my home directory.',
    [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)] + LETTER2,
    ["check_include_exclude", EM],
    [{"type": "vm_file", "path": "~/.eval/letter.txt"}, cmd("head -c 4 ~/Outbox/letter.pdf")],
    [rule(include=["Total sales: 6100. Top item: Monitors.", "Dear team", "Regards"]), X("%PDF")],
    postconfig=[lo_txt("letter.odt")],
    apps=["libreoffice_calc", "libreoffice_writer", "os"],
    family="document content/format",
)
task(
    "multi_apps",
    "long-budget-to-json",
    "Create a file named budget.json in the data folder of the project open in VS Code. It should be a JSON object with one entry per line item on the Budget slide of the open presentation: the item name in lowercase as the key and the amount as a number, without thousands separators, as the value.",
    DECK + VSCODE,
    [EM, EM, EM],
    [
        cmd(INSPECT + "json-get ~/project/data/budget.json travel"),
        cmd(INSPECT + "json-get ~/project/data/budget.json equipment"),
        cmd(INSPECT + "json-get ~/project/data/budget.json training"),
    ],
    [X("18000"), X("42500"), X("9200")],
    apps=["libreoffice_impress", "vs_code"],
)
task(
    "multi_apps",
    "long-photo-slide-outline",
    "Make a copy of photo.png from my Pictures folder scaled to 300 pixels wide, saved as photo-small.png next to it. Insert that smaller picture into the Timeline slide of the open presentation and save the presentation. Finally, write the titles of all the slides, one per line in slide order, to outline.txt in my Documents folder.",
    [ex("mkdir -p ~/Pictures"), fx("photo.png", PHOTO)] + DECK + [XTERM],
    [EM, EM, EM],
    [
        cmd(INSPECT + "image-size ~/Pictures/photo-small.png"),
        slide(5, "images"),
        cmd("grep -v '^ *$' ~/Documents/outline.txt | sed 's/ *$//' | tr '\\n' '|'"),
    ],
    [X("300x200"), X("1"), X(TITLES + "|")],
    apps=["gimp", "libreoffice_impress", "os"],
    family="slides content/format",
)
task(
    "multi_apps",
    "long-inventory-reorder-list",
    'Using the open inventory spreadsheet, find every product with a quantity below 20. Write their names, one per line in the order they appear in the sheet, to reorder.txt in my Documents folder. Then add a column D headed "Value" to the spreadsheet containing quantity times price for each product, and save the spreadsheet.',
    calc_doc("inventory.ods") + [launch("mousepad")],
    [EM, EM],
    [cmd("grep -v '^ *$' ~/Documents/reorder.txt | tr -d ' ' | tr '\\n' '|'"), cmd(INSPECT + "csv-norm ~/.eval/inventory.csv")],
    [X("Notebook|Stapler|"), X("Product,Quantity,Price,Value|Pen,40,1.5,60|Notebook,12,4.25,51|Stapler,3,11,33|Folder,25,0.8,20")],
    postconfig=[TOCSV.format("inventory.ods")],
    apps=["libreoffice_calc", "text_editor"],
    family="spreadsheet content/format",
)

for domain, t in T:
    os.makedirs(f"{ROOT}/{domain}", exist_ok=True)
    json.dump(t, open(f"{ROOT}/{domain}/{t['id']}.json", "w"), indent=2, ensure_ascii=False)
    open(f"{ROOT}/{domain}/{t['id']}.json", "a").write("\n")
print(len(T), "tasks")
