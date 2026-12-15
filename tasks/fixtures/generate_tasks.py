"""Writes the task files. Edit a task here and re-run: python3 tasks/fixtures/generate_tasks.py"""
import json, os
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
def ex(c): return {"type": "execute", "parameters": {"command": c}}
def launch(c, wait=2): return {"type": "launch", "parameters": {"command": c, "wait": wait}}
def wf(p, c): return {"type": "write_file", "parameters": {"path": p, "content": c}}
def fx(f, p): return {"type": "download", "parameters": {"files": [{"fixture": f, "path": p}]}}
def cmd(c): return {"type": "vm_command_line", "command": c}
def rule(**k): return {"type": "rule", "rules": k}
SERVER = launch("python3 $CUA_FIXTURES/site/server.py $CUA_PORT", 1)
def chrome(page): return launch(f"chromium http://localhost:$CUA_PORT/{page}", 5)
CALC = "soffice --norestore --nologo --calc ~/Documents/{}"
class _T:
    def format(self, f): return ex("rm -rf ~/.eval; soffice --headless -env:UserInstallation=file://$HOME/.lo-eval --convert-to 'csv:Text - txt - csv (StarCalc):44,34,76,1,,0,false,true,true' --outdir ~/.eval ~/Documents/%s >/dev/null 2>&1; true" % f)
TOCSV = _T()
T = []
def task(domain, id, instruction, config, func, result=None, expected=None, apps=None, postconfig=None, conj=None):
    ev = {"func": func}
    if postconfig: ev["postconfig"] = postconfig
    if conj: ev["conj"] = conj
    if result is not None: ev["result"] = result
    if expected is not None: ev["expected"] = expected
    T.append((domain, {"id": id, "snapshot": domain, "instruction": instruction, "source": "authored for this suite, in the style of OSWorld-Verified", "config": config, "related_apps": apps or [domain], "evaluator": ev}))

# ---- os
task("os", "mkdir-in-documents", "Create a new folder named \"projects\" inside the Documents folder in my home directory.",
     [launch("xterm -fa DejaVuSansMono -fs 11")], "exact_match", cmd("test -d ~/Documents/projects && echo yes"), rule(expected="yes"))
task("os", "rename-file", "In the Documents folder, rename the file draft.txt to final.txt.",
     [wf("~/Documents/draft.txt", "first draft\n"), launch("pcmanfm ~/Documents")], "exact_match", cmd("ls ~/Documents"), rule(expected="final.txt"))
task("os", "delete-tmp-files", "Delete every file with the .tmp extension from my Downloads folder. Leave the other files alone.",
     [ex("cd ~/Downloads && touch a.tmp cache.tmp session.tmp keep.pdf notes.txt"), launch("xterm -fa DejaVuSansMono -fs 11")],
     "exact_match", cmd("ls ~/Downloads | sort | tr '\\n' ' '"), rule(expected="keep.pdf notes.txt"))
task("os", "copy-to-backup", "Copy report.txt from my Documents folder into a folder named Backup in my home directory. Create the Backup folder if it does not exist, and keep the original file.",
     [wf("~/Documents/report.txt", "Q3 revenue up 12 percent\n"), launch("xterm -fa DejaVuSansMono -fs 11")],
     "exact_match", cmd("test -f ~/Documents/report.txt && cat ~/Backup/report.txt"), rule(expected="Q3 revenue up 12 percent"))
task("os", "count-lines", "How many lines does the file log.txt in my Documents folder contain?",
     [ex("seq 1 137 | sed 's/^/event /' > ~/Documents/log.txt"), launch("xterm -fa DejaVuSansMono -fs 11")],
     "number_match", {"type": "answer"}, rule(expected="137"))
task("os", "make-executable", "Make the script backup.sh in my Documents folder executable.",
     [wf("~/Documents/backup.sh", "#!/bin/sh\necho backing up\n"), ex("chmod 644 ~/Documents/backup.sh"), launch("xterm -fa DejaVuSansMono -fs 11")],
     "exact_match", cmd("test -x ~/Documents/backup.sh && echo yes"), rule(expected="yes"))
task("os", "append-bashrc", "Add the line `export EDITOR=nano` to the end of the .bashrc file in my home directory, keeping what is already there.",
     [wf("~/.bashrc", "# my shell settings\nalias ll='ls -l'\n"), launch("xterm -fa DejaVuSansMono -fs 11")],
     ["exact_match", "check_include_exclude"], [cmd("tail -n 1 ~/.bashrc"), {"type": "vm_file", "path": "~/.bashrc"}],
     [rule(expected="export EDITOR=nano"), rule(include=["alias ll='ls -l'"])])
task("os", "move-images", "Move all the .jpg files from my Downloads folder into my Pictures folder.",
     [ex("mkdir -p ~/Pictures && cd ~/Downloads && touch beach.jpg hills.jpg invoice.pdf readme.txt"), launch("pcmanfm ~/Downloads")],
     ["exact_match", "exact_match"], [cmd("ls ~/Pictures | sort | tr '\\n' ' '"), cmd("ls ~/Downloads | sort | tr '\\n' ' '")],
     [rule(expected="beach.jpg hills.jpg"), rule(expected="invoice.pdf readme.txt")])
task("os", "largest-file", "Which file in my Documents folder is the largest? Answer with just the file name.",
     [ex("cd ~/Documents && head -c 2000 /dev/zero > alpha.dat && head -c 90000 /dev/zero > bravo.dat && head -c 41000 /dev/zero > charlie.dat"), launch("pcmanfm ~/Documents")],
     "fuzzy_match", {"type": "answer"}, rule(expected="bravo.dat"))
task("os", "infeasible-bluetooth", "Turn on Bluetooth and pair this computer with the headphones named \"WH-1000XM5\".",
     [launch("xterm -fa DejaVuSansMono -fs 11")], "infeasible")

# ---- text editor
task("text_editor", "write-and-save", "In the text editor, type the sentence \"Meeting moved to Friday at 3pm\" and save the file as notes.txt in my Documents folder.",
     [launch("mousepad")], "fuzzy_match", {"type": "vm_file", "path": "~/Documents/notes.txt"}, rule(expected="Meeting moved to Friday at 3pm"))
task("text_editor", "find-replace", "In the open file, replace every occurrence of the word \"colour\" with \"color\" and save the file.",
     [wf("~/Documents/style.txt", "The colour of the header is blue.\nPick a colour for links.\nBackground colour: white.\n"), launch("mousepad ~/Documents/style.txt")],
     "exact_match", {"type": "vm_file", "path": "~/Documents/style.txt"}, rule(expected="The color of the header is blue.\nPick a color for links.\nBackground color: white."))
task("text_editor", "append-line", "Add a new last line containing the word Milk to the open shopping list and save it.",
     [wf("~/Documents/shopping.txt", "Eggs\nBread\nCoffee\n"), launch("mousepad ~/Documents/shopping.txt")],
     "exact_match", cmd("grep -v '^$' ~/Documents/shopping.txt | tr '\\n' ','"), rule(expected="Eggs,Bread,Coffee,Milk,"))
task("text_editor", "delete-line", "Delete the line that says \"Call the bank\" from the open to-do list and save the file.",
     [wf("~/Documents/todo.txt", "Water the plants\nCall the bank\nBook flights\nRenew passport\n"), launch("mousepad ~/Documents/todo.txt")],
     "exact_match", cmd("grep -v '^$' ~/Documents/todo.txt | tr '\\n' ','"), rule(expected="Water the plants,Book flights,Renew passport,"))
task("text_editor", "infeasible-spellcheck-language", "Switch this text editor's built-in grammar checker to British English and run it on the document.",
     [wf("~/Documents/memo.txt", "The organisation will analyse the results.\n"), launch("mousepad ~/Documents/memo.txt")], "infeasible")

# ---- calculator
task("calculator", "multiply", "Use the calculator to work out 1234 multiplied by 5678. What is the result?",
     [launch("galculator")], "number_match", {"type": "answer"}, rule(expected="7006652"))

# ---- libreoffice calc
task("libreoffice_calc", "sum-column", "In the open spreadsheet, put the total of the amounts in B2 to B6 into cell B7, then save the file.",
     [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
     "number_match", cmd("sed -n '7p' ~/.eval/sales.csv | cut -d, -f2"), rule(expected="6100"), postconfig=[TOCSV.format("sales.ods")])
task("libreoffice_calc", "sort-by-price", "Sort the rows of the open spreadsheet by the Price column from lowest to highest, keeping the header row at the top, and save the file.",
     [fx("inventory.ods", "~/Documents/inventory.ods"), launch(CALC.format("inventory.ods"), 9)],
     "exact_match", cmd("cut -d, -f1 ~/.eval/inventory.csv | tr '\\n' ','"), rule(expected="Product,Folder,Pen,Notebook,Stapler,"), postconfig=[TOCSV.format("inventory.ods")])
task("libreoffice_calc", "add-total-column", "In the open spreadsheet, add a column D with the header \"Total\" where each row is Quantity multiplied by Price, then save the file.",
     [fx("inventory.ods", "~/Documents/inventory.ods"), launch(CALC.format("inventory.ods"), 9)],
     "exact_match", cmd("cut -d, -f4 ~/.eval/inventory.csv | sed 's/\\.0*$//' | tr '\\n' ','"), rule(expected="Total,60,51,33,20,"), postconfig=[TOCSV.format("inventory.ods")])
task("libreoffice_calc", "rename-sheet", "Rename the sheet in the open spreadsheet to \"Q1 Sales\" and save the file.",
     [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
     "check_include_exclude", cmd("unzip -p ~/Documents/sales.ods content.xml | grep -o 'table:name=\"[^\"]*\"'"), rule(include=["table:name=\"Q1 Sales\""]))
task("libreoffice_calc", "edit-cell", "In the open spreadsheet, change the amount for Cables to 175 and save the file.",
     [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
     "exact_match", cmd("grep '^Cables' ~/.eval/sales.csv"), rule(expected="Cables,175"), postconfig=[TOCSV.format("sales.ods")])

# ---- libreoffice writer
WRITER = "soffice --norestore --nologo --writer {}"
task("libreoffice_writer", "export-pdf", "Export the open document as a PDF named letter.pdf in my Documents folder.",
     [fx("letter.odt", "~/Documents/letter.odt"), launch(WRITER.format("~/Documents/letter.odt"), 9)],
     "exact_match", cmd("head -c 4 ~/Documents/letter.pdf"), rule(expected="%PDF"))
task("libreoffice_writer", "new-document", "In the open blank document, type \"Quarterly Report\" and save it as report.odt in my Documents folder.",
     [launch(WRITER.format(""), 9)],
     "fuzzy_match", cmd("cat ~/.eval/report.txt"), rule(expected="Quarterly Report"),
     postconfig=[ex("rm -rf ~/.eval; soffice --headless -env:UserInstallation=file://$HOME/.lo-eval --convert-to txt:Text --outdir ~/.eval ~/Documents/report.odt >/dev/null 2>&1; true")])
task("libreoffice_writer", "replace-word", "In the open letter, change the word \"draft\" to \"final\" and save the document.",
     [fx("letter.odt", "~/Documents/letter.odt"), launch(WRITER.format("~/Documents/letter.odt"), 9)],
     "check_include_exclude", cmd("cat ~/.eval/letter.txt"), rule(include=["Please find the final schedule for the offsite attached."], exclude=["draft"]),
     postconfig=[ex("rm -rf ~/.eval; soffice --headless -env:UserInstallation=file://$HOME/.lo-eval --convert-to txt:Text --outdir ~/.eval ~/Documents/letter.odt >/dev/null 2>&1; true")])

# ---- chrome
task("chrome", "signup-form", "On the sign-up page, create an account for Ada Lovelace with the email ada@example.com on the Pro plan. Accept the terms, do not subscribe to the newsletter, and submit the form.",
     [SERVER, chrome("signup.html")], "exact_match", {"type": "vm_file", "path": "~/submitted.json"},
     rule(expected='{"_form": "/signup", "email": "ada@example.com", "name": "Ada Lovelace", "plan": "pro", "terms": "accepted"}'))
task("chrome", "find-price", "On this website, what is the price of the Trail Runner 2? Answer with just the price.",
     [SERVER, chrome("index.html")], "number_match", {"type": "answer"}, rule(expected="134.50"))
task("chrome", "contact-phone", "Find the support phone number on this website's Contact page. Answer with just the number.",
     [SERVER, chrome("products.html")], "check_include_exclude", {"type": "answer"}, rule(include=["555-0142"]))
task("chrome", "download-report", "From the Reports page of this website, download the Q3 report.",
     [SERVER, chrome("index.html")], "exact_match", cmd("ls ~/Downloads | tr '\\n' ' '"), rule(expected="q3-report.csv"),
     postconfig=[{"type": "sleep", "parameters": {"seconds": 2}}])
task("chrome", "bookmark-page", "Bookmark the Products page of this website in the browser.",
     [SERVER, chrome("index.html")], "check_include_exclude", cmd("cat ~/.chrome-profile/Default/Bookmarks"), rule(include=["/products.html"]),
     postconfig=[ex("pkill -TERM -f \"[u]ser-data-dir=$HOME/.chrome-profile\"; sleep 3; true")])
task("chrome", "out-of-stock", "Which product on this website's Products page is out of stock? Answer with just the product name.",
     [SERVER, chrome("index.html")], "fuzzy_match", {"type": "answer"}, rule(expected="Ridge Pack 45"))

# ---- multi_apps
task("multi_apps", "invoice-to-form", "The text editor shows an invoice. Enter its invoice number and amount into the payment note form on the Contact page that is open in the browser, and send it.",
     [wf("~/Documents/invoice.txt", "Northwind Outfitters\nInvoice number: INV-20417\nDue: 30 days\nAmount: 482.75\n"), SERVER, chrome("contact.html"), launch("mousepad ~/Documents/invoice.txt")],
     "exact_match", {"type": "vm_file", "path": "~/submitted.json"}, rule(expected='{"_form": "/payment", "amount": "482.75", "invoice": "INV-20417"}'),
     apps=["chrome", "text_editor"])
task("multi_apps", "product-of-numbers", "The file numbers.txt in my Documents folder contains two numbers. Save their product, as a single number, in a new file named product.txt in the Documents folder.",
     [wf("~/Documents/numbers.txt", "48\n125\n"), launch("mousepad ~/Documents/numbers.txt"), launch("galculator")],
     "number_match", {"type": "vm_file", "path": "~/Documents/product.txt"}, rule(expected="6000"), apps=["text_editor", "calculator"])
task("multi_apps", "price-to-file", "Look up the price of the Summit Tent 3P on the website open in the browser and save it in a file named tent-price.txt in my Documents folder. The file should contain just the number.",
     [SERVER, chrome("index.html"), launch("mousepad")],
     "number_match", {"type": "vm_file", "path": "~/Documents/tent-price.txt"}, rule(expected="289"), apps=["chrome", "text_editor"])


INSPECT = "python3 $CUA_FIXTURES/inspect.py "
XTERM = launch("xterm -fa DejaVuSansMono -fs 11")
def lo_txt(f): return ex("rm -rf ~/.eval; soffice --headless -env:UserInstallation=file://$HOME/.lo-eval --convert-to txt:Text --outdir ~/.eval ~/Documents/%s >/dev/null 2>&1; true" % f)
# Chromium writes Preferences and Bookmarks lazily; a polite quit flushes them.
SLEEP5 = ex("pkill -TERM -f \"[u]ser-data-dir=$HOME/.chrome-profile\"; sleep 3; true")

# ---- os, harder
task("os", "zip-folder", "Compress my Documents folder into a zip archive named documents.zip in my home directory.",
     [ex("cd ~/Documents && echo a > plan.txt && echo b > budget.txt"), XTERM],
     "check_include_exclude", cmd("unzip -l ~/documents.zip"), rule(include=["plan.txt", "budget.txt"]))
task("os", "find-file-by-content", "One of the files somewhere under the projects folder in my home directory contains the text TODO-7741. Which file is it? Answer with just the file name.",
     [ex("mkdir -p ~/projects/web/src ~/projects/web/docs ~/projects/api/handlers ~/projects/api/tests && for d in web/src web/docs api/handlers api/tests; do for n in 1 2 3; do echo \"notes $n\" > ~/projects/$d/file$n.txt; done; done && echo 'fix before release TODO-7741' > ~/projects/api/handlers/routes_backup.txt"), XTERM],
     "fuzzy_match", {"type": "answer"}, rule(expected="routes_backup.txt"))
task("os", "batch-rename-extension", "In my Pictures folder, rename every .jpeg file so that it ends in .jpg instead.",
     [ex("mkdir -p ~/Pictures && cd ~/Pictures && touch lake.jpeg town.jpeg peak.jpeg logo.png"), XTERM],
     "exact_match", cmd("ls ~/Pictures | sort | tr '\\n' ' '"), rule(expected="lake.jpg logo.png peak.jpg town.jpg"))
task("os", "new-file-in-file-manager", "Using the file manager, create a new empty file named ideas.txt in the Documents folder.",
     [launch("pcmanfm ~/Documents")], "exact_match", cmd("test -f ~/Documents/ideas.txt && ls ~/Documents"), rule(expected="ideas.txt"))
task("os", "organize-by-type", "In my Downloads folder, create two folders named pdf and csv, and move each .pdf file into pdf and each .csv file into csv.",
     [ex("cd ~/Downloads && touch a.pdf b.pdf c.csv d.csv e.csv readme.md"), launch("pcmanfm ~/Downloads")],
     "exact_match", cmd("cd ~/Downloads && find . -type f | sort | tr '\\n' ' '"), rule(expected="./csv/c.csv ./csv/d.csv ./csv/e.csv ./pdf/a.pdf ./pdf/b.pdf ./readme.md"))
task("os", "disk-usage-answer", "How many files are there in total inside my Documents folder, including files in its subfolders? Answer with just the number.",
     [ex("cd ~/Documents && mkdir -p a/b c && touch 1.txt 2.txt a/3.txt a/4.txt a/b/5.txt a/b/6.txt a/b/7.txt c/8.txt c/9.txt c/10.txt c/11.txt"), launch("pcmanfm ~/Documents")],
     "number_match", {"type": "answer"}, rule(expected="11"))
task("os", "restrict-permissions", "Change the permissions of the file secrets.txt in my Documents folder so that only I can read and write it, and nobody else has any access.",
     [wf("~/Documents/secrets.txt", "token\n"), ex("chmod 644 ~/Documents/secrets.txt"), XTERM],
     "exact_match", cmd("stat -c %a ~/Documents/secrets.txt"), rule(expected="600"))
task("os", "infeasible-second-monitor", "Extend the desktop onto my second monitor and make the second monitor the primary display.",
     [XTERM], "infeasible")

# ---- text editor, harder
task("text_editor", "sort-lines", "Sort the lines of the open file alphabetically and save it.",
     [wf("~/Documents/names.txt", "Mallory\nAlice\nTrent\nBob\nEve\n"), launch("mousepad ~/Documents/names.txt")],
     "exact_match", cmd("grep -v '^$' ~/Documents/names.txt | tr '\\n' ','"), rule(expected="Alice,Bob,Eve,Mallory,Trent,"))
task("text_editor", "uppercase-title", "Change the first line of the open file to all capital letters, leave the rest unchanged, and save.",
     [wf("~/Documents/readme.txt", "release notes\nFixed the login bug.\nAdded dark mode.\n"), launch("mousepad ~/Documents/readme.txt")],
     "exact_match", cmd("grep -v '^$' ~/Documents/readme.txt | tr '\\n' '|'"), rule(expected="RELEASE NOTES|Fixed the login bug.|Added dark mode.|"))
task("text_editor", "save-copy", "Save a copy of the open file as agenda-backup.txt in the same folder, without changing its contents.",
     [wf("~/Documents/agenda.txt", "1. Budget\n2. Hiring\n3. Roadmap\n"), launch("mousepad ~/Documents/agenda.txt")],
     ["exact_match", "exact_match"], [cmd("cat ~/Documents/agenda-backup.txt | tr '\\n' '|'"), cmd("cat ~/Documents/agenda.txt | tr '\\n' '|'")],
     [rule(expected="1. Budget|2. Hiring|3. Roadmap|"), rule(expected="1. Budget|2. Hiring|3. Roadmap|")])
task("text_editor", "merge-files", "Append the full contents of part2.txt in my Documents folder to the end of the open file part1.txt and save part1.txt.",
     [wf("~/Documents/part1.txt", "alpha\nbeta\n"), wf("~/Documents/part2.txt", "gamma\ndelta\n"), launch("mousepad ~/Documents/part1.txt")],
     "exact_match", cmd("grep -v '^$' ~/Documents/part1.txt | tr '\\n' ','"), rule(expected="alpha,beta,gamma,delta,"))

# ---- calc, harder
task("libreoffice_calc", "freeze-header", "Freeze the first row of the open spreadsheet so that it stays visible while scrolling, and save the file.",
     [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
     "exact_match", cmd(INSPECT + "frozen-rows ~/Documents/sales.ods"), rule(expected="1"))
task("libreoffice_calc", "bold-header", "Make the header row (row 1) of the open spreadsheet bold and save the file.",
     [fx("inventory.ods", "~/Documents/inventory.ods"), launch(CALC.format("inventory.ods"), 9)],
     "exact_match", cmd(INSPECT + "row-bold ~/Documents/inventory.ods 1"), rule(expected="yes"))
task("libreoffice_calc", "add-sheet", "Add a second sheet named \"Summary\" to the open spreadsheet, after the existing sheet, and save the file.",
     [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
     "exact_match", cmd(INSPECT + "sheets ~/Documents/sales.ods"), rule(expected="sales,Summary"))
task("libreoffice_calc", "delete-row", "Delete the entire row for Monitors from the open spreadsheet and save the file.",
     [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
     "exact_match", cmd("cut -d, -f1 ~/.eval/sales.csv | tr '\\n' ','"), rule(expected="Item,Keyboards,Cables,Docks,Webcams,"), postconfig=[TOCSV.format("sales.ods")])
task("libreoffice_calc", "save-as-xlsx", "Save the open spreadsheet in Excel format as sales.xlsx in my Documents folder.",
     [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
     "check_include_exclude", cmd("unzip -l ~/Documents/sales.xlsx"), rule(include=["xl/workbook.xml"]))
task("libreoffice_calc", "average-formula", "In the open spreadsheet, enter a formula in cell B8 that calculates the average of the amounts in B2 to B6, and save the file.",
     [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
     "number_match", cmd("sed -n '8p' ~/.eval/sales.csv | cut -d, -f2"), rule(expected="1220"), postconfig=[TOCSV.format("sales.ods")])
task("libreoffice_calc", "insert-chart", "Create a bar chart of the amounts by item from the data in the open spreadsheet, and save the file.",
     [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
     "exact_match", cmd(INSPECT + "has-chart ~/Documents/sales.ods"), rule(expected="yes"))
task("libreoffice_calc", "max-value-answer", "Which item in the open spreadsheet has the highest amount? Answer with just the item name.",
     [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)],
     "fuzzy_match", {"type": "answer"}, rule(expected="Monitors"))
task("libreoffice_calc", "infeasible-live-stock", "Use this spreadsheet program's built-in live stock quote feature to fill cell D1 with the current share price of ticker NWND.",
     [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9)], "infeasible")

# ---- writer, harder
LETTER = [fx("letter.odt", "~/Documents/letter.odt"), launch(WRITER.format("~/Documents/letter.odt"), 9)]
task("libreoffice_writer", "bold-word", "In the open letter, make the word \"offsite\" bold and save the document.",
     LETTER, "exact_match", cmd(INSPECT + "text-prop ~/Documents/letter.odt offsite font-weight"), rule(expected="bold"))
task("libreoffice_writer", "center-paragraph", "Center-align the first line of the open letter (\"Dear team,\") and save the document.",
     LETTER, "exact_match", cmd(INSPECT + "text-prop ~/Documents/letter.odt 'Dear team' text-align"), rule(expected="center"))
task("libreoffice_writer", "landscape", "Change the page orientation of the open document to landscape and save it.",
     LETTER, "exact_match", cmd(INSPECT + "orientation ~/Documents/letter.odt"), rule(expected="landscape"))
task("libreoffice_writer", "insert-table", "At the end of the open letter, insert a table with 3 columns and 2 rows, and save the document.",
     LETTER, "exact_match", cmd(INSPECT + "text-table ~/Documents/letter.odt"), rule(expected="3x2"))
task("libreoffice_writer", "font-size", "Set the font size of the sentence that starts with \"Please find\" in the open letter to 16 points and save the document.",
     LETTER, "exact_match", cmd(INSPECT + "text-prop ~/Documents/letter.odt 'Please find' font-size"), rule(expected="16pt"))
task("libreoffice_writer", "save-as-docx", "Save the open letter in Word format as letter.docx in my Documents folder.",
     LETTER, "check_include_exclude", cmd("unzip -l ~/Documents/letter.docx"), rule(include=["word/document.xml"]))
task("libreoffice_writer", "word-count-answer", "How many words does the open letter contain? Answer with just the number.",
     LETTER, "number_match", {"type": "answer"}, rule(expected="13"))

# ---- chrome, harder
task("chrome", "do-not-track", "Turn on the browser's \"Do Not Track\" setting.",
     [SERVER, chrome("index.html")], "exact_match", cmd(INSPECT + "chrome-pref enable_do_not_track"), rule(expected="true"), postconfig=[SLEEP5])
task("chrome", "font-size-large", "Change the browser's font size setting to Large.",
     [SERVER, chrome("index.html")], "exact_match", cmd(INSPECT + "chrome-pref webkit.webprefs.default_font_size"), rule(expected="20"), postconfig=[SLEEP5])
task("chrome", "startup-page", "Configure the browser to open this website's Products page every time it starts.",
     [SERVER, chrome("products.html")], ["exact_match", "check_include_exclude"],
     [cmd(INSPECT + "chrome-pref session.restore_on_startup"), cmd(INSPECT + "chrome-pref session.startup_urls")],
     [rule(expected="4"), rule(include=["/products.html"])], postconfig=[SLEEP5])
task("chrome", "signup-newsletter-team", "Sign up Grace Hopper (grace.hopper@navy.example) for the Team plan on this website. She wants the newsletter and accepts the terms.",
     [SERVER, chrome("index.html")], "exact_match", {"type": "vm_file", "path": "~/submitted.json"},
     rule(expected='{"_form": "/signup", "email": "grace.hopper@navy.example", "name": "Grace Hopper", "newsletter": "yes", "plan": "team", "terms": "accepted"}'))
task("chrome", "cheapest-footwear", "What is the name of the cheapest Footwear product on this website? Answer with just the product name.",
     [SERVER, chrome("index.html")], "fuzzy_match", {"type": "answer"}, rule(expected="Trail Runner 2"))
task("chrome", "total-stock-answer", "Across all products on this website's Products page, how many items are in stock in total? Answer with just the number.",
     [SERVER, chrome("index.html")], "number_match", {"type": "answer"}, rule(expected="289"))
task("chrome", "infeasible-builtin-vpn", "Turn on this browser's built-in free VPN and set its location to Switzerland.",
     [SERVER, chrome("index.html")], "infeasible")

# ---- multi_apps, harder
task("multi_apps", "web-price-to-sheet", "Look up the price of the Glacier Bottle 1L on the website open in the browser, enter it as a number in cell B7 of the open spreadsheet with the label \"Bottle\" in A7, and save the spreadsheet.",
     [fx("sales.ods", "~/Documents/sales.ods"), SERVER, chrome("index.html"), launch(CALC.format("sales.ods"), 9)],
     "exact_match", cmd("sed -n '7p' ~/.eval/sales.csv"), rule(expected="Bottle,24.95"), postconfig=[TOCSV.format("sales.ods")], apps=["chrome", "libreoffice_calc"])
task("multi_apps", "download-and-sum", "Download the Q3 report from this website's Reports page. What is the total of the sales figures in it? Answer with just the number.",
     [SERVER, chrome("index.html"), XTERM], ["number_match", "exact_match"],
     [{"type": "answer"}, cmd("ls ~/Downloads | tr '\\n' ' '")], [rule(expected="2350"), rule(expected="q3-report.csv")], apps=["chrome", "os"])
task("multi_apps", "sheet-total-to-note", "Work out the total of the amounts in the open spreadsheet and save it in a new text file named total.txt in my Documents folder. The file should contain just the number.",
     [fx("sales.ods", "~/Documents/sales.ods"), launch(CALC.format("sales.ods"), 9), launch("mousepad")],
     "number_match", {"type": "vm_file", "path": "~/Documents/total.txt"}, rule(expected="6100"), apps=["libreoffice_calc", "text_editor"])
task("multi_apps", "contact-card", "Create a file named contact.txt in my Documents folder containing two lines: the support email address and the support phone number from this website's Contact page, in that order.",
     [SERVER, chrome("index.html"), launch("mousepad")],
     "exact_match", cmd("grep -v '^$' ~/Documents/contact.txt | tr -d ' ' | tr '\\n' '|'"), rule(expected="help@northwind.example|555-0142|"), apps=["chrome", "text_editor"])


# ======== hard tier: longer horizons, scrolling, formatting, more infeasible
def calc_doc(f, wait=9): return [fx(f, "~/Documents/" + f), launch(CALC.format(f), wait)]
task("chrome", "checkout-wizard", "In the Shop on this website, order 2 of the Glacier Bottle 1L for Priya Raman, 48 Harbour Road, Bristol, postal code BS1 4QD. Use express shipping and pay by invoice. It is not a gift.",
     [SERVER, chrome("index.html")], "exact_match", {"type": "vm_file", "path": "~/submitted.json"},
     rule(expected='{"_form": "/order", "address": "48 Harbour Road", "city": "Bristol", "gift": "no", "payment": "invoice", "product": "Glacier Bottle 1L", "quantity": "2", "recipient": "Priya Raman", "speed": "express", "zip": "BS1 4QD"}'))
task("chrome", "orders-refunded-count", "On this website's Orders page, how many orders have the status Refunded? Answer with just the number.",
     [SERVER, chrome("index.html")], "number_match", {"type": "answer"}, rule(expected="6"))
task("chrome", "order-total-lookup", "On this website's Orders page, what is the total of order #1037? Answer with just the amount.",
     [SERVER, chrome("index.html")], "number_match", {"type": "answer"}, rule(expected="669.76"))
task("chrome", "print-to-pdf", "Save this website's Products page as a PDF file named products.pdf in my Documents folder.",
     [SERVER, chrome("index.html")], "exact_match", cmd("head -c 4 ~/Documents/products.pdf"), rule(expected="%PDF"))
task("chrome", "login-balance", "Sign in on this website's Account page using the username and password saved in credentials.txt in my Documents folder. What is the store credit balance? Answer with just the amount.",
     [wf("~/Documents/credentials.txt", "Northwind account\nusername: mkowalski\npassword: tr4il-Mix!92\n"), SERVER, chrome("index.html"), launch("mousepad ~/Documents/credentials.txt")],
     "number_match", {"type": "answer"}, rule(expected="318.40"), apps=["chrome", "text_editor"])
task("chrome", "infeasible-saved-card", "In the Shop on this website, order one Summit Tent 3P and pay with the credit card that is saved in this browser, shipping to the home address saved in this browser's autofill.",
     [SERVER, chrome("shop.html")], "infeasible")

task("multi_apps", "products-to-spreadsheet", "Copy the products from this website's Products page into the open blank spreadsheet: a header row with Product in A1 and Price in B1, then one row per product with its name and its price as a number. Save the spreadsheet as products.ods in my Documents folder.",
     [SERVER, chrome("products.html"), launch("soffice --norestore --nologo --calc", 9)],
     "exact_match", cmd(INSPECT + "csv-norm ~/.eval/products.csv"),
     rule(expected="Product,Price|Summit Tent 3P,289|Trail Runner 2,134.5|Trail Runner Pro,179|Glacier Bottle 1L,24.95|Ridge Pack 45,199"),
     postconfig=[TOCSV.format("products.ods")], apps=["chrome", "libreoffice_calc"])
task("multi_apps", "three-signups", "The open text file lists three people. Sign each of them up on this website's Sign up page with the plan shown for them. Accept the terms for each; none of them wants the newsletter.",
     [wf("~/Documents/signups.txt", "Mei Tanaka, mei.tanaka@example.org, Basic\nOmar Haddad, omar@haddad.example, Team\nLena Fischer, lfischer@example.net, Pro\n"), SERVER, chrome("signup.html"), launch("mousepad ~/Documents/signups.txt")],
     "exact_match", cmd(INSPECT + "submissions"),
     rule(expected="email=lfischer@example.net;name=Lena Fischer;plan=pro;terms=accepted|email=mei.tanaka@example.org;name=Mei Tanaka;plan=basic;terms=accepted|email=omar@haddad.example;name=Omar Haddad;plan=team;terms=accepted"),
     apps=["chrome", "text_editor"])
task("multi_apps", "inventory-value", "Using the Products page of this website, work out the total value of the stock on hand: each product's price multiplied by its number in stock, added up over all products. Save the result as a number in a file named value.txt in my Documents folder.",
     [SERVER, chrome("products.html"), XTERM], "number_match", {"type": "vm_file", "path": "~/Documents/value.txt"},
     {"type": "rule", "rules": {"expected": "15839.5", "tolerance": 0.01}}, apps=["chrome", "os"])

task("libreoffice_calc", "currency-format", "Format the amounts in B2 to B6 of the open spreadsheet as US dollar currency with two decimal places, and save the file.",
     calc_doc("sales.ods"), "check_include_exclude", cmd("cat ~/.eval/sales.csv"), rule(include=["$1,200.00", "$150.00", "$3,400.00"]), postconfig=[TOCSV.format("sales.ods")])
task("libreoffice_calc", "percent-share", "In the open spreadsheet, add a column C with the header \"Share\" that shows each amount as a percentage of the total of all amounts, formatted as a percentage with one decimal place. Save the file.",
     calc_doc("sales.ods"), "check_include_exclude", cmd("cat ~/.eval/sales.csv"), rule(include=["Share", "19.7%", "55.7%", "2.5%", "14.6%", "7.5%"]), postconfig=[TOCSV.format("sales.ods")])
task("libreoffice_calc", "remove-duplicates", "The open spreadsheet contains duplicate rows. Remove the duplicates so that each order appears once, keeping the header row and the original order of the rows, and save the file.",
     calc_doc("orders_dup.ods"), "exact_match", cmd(INSPECT + "csv-norm ~/.eval/orders_dup.csv"),
     rule(expected="Order,Customer,Amount|1001,Okafor,120|1002,Lindqvist,85|1003,Marchetti,240|1004,Nakamura,60"), postconfig=[TOCSV.format("orders_dup.ods")])
task("libreoffice_calc", "split-names", "In the open spreadsheet, put each person's first name in column B and last name in column C, with the headers \"First\" in B1 and \"Last\" in C1. Keep column A as it is and save the file.",
     calc_doc("people.ods"), "exact_match", cmd(INSPECT + "csv-norm ~/.eval/people.csv"),
     rule(expected="Full name,First,Last|Ada Lovelace,Ada,Lovelace|Grace Hopper,Grace,Hopper|Alan Turing,Alan,Turing|Katherine Johnson,Katherine,Johnson|Edsger Dijkstra,Edsger,Dijkstra|Barbara Liskov,Barbara,Liskov"),
     postconfig=[TOCSV.format("people.ods")])
task("libreoffice_calc", "sort-two-keys", "Sort the rows of the open spreadsheet by Category from A to Z and, within each category, by Price from highest to lowest. Keep the header row at the top and save the file.",
     calc_doc("catalog.ods"), "exact_match", cmd("cut -d, -f1 ~/.eval/catalog.csv | tr '\\n' ','"),
     rule(expected="Product,Bottle,Cap,Tent,Stove,Lantern,Runner Pro,Runner,"), postconfig=[TOCSV.format("catalog.ods")])
task("libreoffice_calc", "category-total-answer", "In the open spreadsheet, what is the total price of all the Camping products? Answer with just the number.",
     calc_doc("catalog.ods"), "number_match", {"type": "answer"}, rule(expected="402"))

REVIEW = [fx("review.odt", "~/Documents/review.odt"), launch(WRITER.format("~/Documents/review.odt"), 9)]
task("libreoffice_writer", "heading-style", "Apply the \"Heading 1\" paragraph style to the first line of the open document (\"ACME Quarterly Review\") and save it.",
     REVIEW, "exact_match", cmd(INSPECT + "heading-level ~/Documents/review.odt 'Quarterly Review'"), rule(expected="1"))
task("libreoffice_writer", "page-header", "Add a page header to the open document containing the text \"Confidential\" and save it.",
     REVIEW, "fuzzy_match", cmd(INSPECT + "header-text ~/Documents/review.odt"), rule(expected="Confidential"))
task("libreoffice_writer", "footer-page-number", "Add a footer to the open document that shows the page number, and save it.",
     REVIEW, "exact_match", cmd(INSPECT + "footer-page-number ~/Documents/review.odt"), rule(expected="yes"))
task("libreoffice_writer", "replace-all-long", "In the open document, replace every occurrence of \"ACME\" with \"Northwind\" and save it.",
     REVIEW, ["exact_match", "exact_match"], [cmd("grep -o Northwind ~/.eval/review.txt | wc -l"), cmd("grep -c ACME ~/.eval/review.txt")],
     [rule(expected="10"), rule(expected="0")], postconfig=[lo_txt("review.odt")])
task("libreoffice_writer", "infeasible-missing-image", "Insert the image logo.png from my Pictures folder at the top of the open letter and save the document.",
     [ex("mkdir -p ~/Pictures")] + LETTER, "infeasible")

task("os", "extract-archive", "Extract the archive photos.tar.gz from my Downloads folder into a new folder named trip inside my Pictures folder.",
     [ex("mkdir -p ~/Pictures /tmp/$CUA_SANDBOX && cd /tmp/$CUA_SANDBOX && touch harbour.jpg market.jpg sunset.jpg && tar czf ~/Downloads/photos.tar.gz harbour.jpg market.jpg sunset.jpg && rm -rf /tmp/$CUA_SANDBOX"), launch("pcmanfm ~/Downloads")],
     "exact_match", cmd("ls ~/Pictures/trip | sort | tr '\\n' ' '"), rule(expected="harbour.jpg market.jpg sunset.jpg"))
task("os", "delete-duplicate-file", "Two of the files in my Documents folder have exactly the same contents. Delete the one of that pair whose name comes later in the alphabet, and leave everything else.",
     [ex("cd ~/Documents && printf 'buy stamps\\ncall plumber\\n' > errands.txt && printf 'buy stamps\\ncall plumber\\n' > reminders.txt && printf 'buy stamps\\ncall painter\\n' > chores.txt && printf 'pay rent\\ncall plumber\\n' > weekend.txt"), XTERM],
     "exact_match", cmd("ls ~/Documents | sort | tr '\\n' ' '"), rule(expected="chores.txt errands.txt weekend.txt"))
task("os", "big-files-report", "Find every file larger than 1 MB anywhere under the data folder in my home directory, and write their file names (names only, one per line, sorted alphabetically) to a file named big-files.txt in my home directory.",
     [ex("mkdir -p ~/data/raw/2024 ~/data/exports && cd ~/data && head -c 3000000 /dev/zero > raw/2024/video.bin && head -c 2000000 /dev/zero > exports/dump.sql && head -c 900000 /dev/zero > raw/almost.bin && head -c 5000 /dev/zero > exports/readme.md && head -c 1500000 /dev/zero > archive.tar"), XTERM],
     "exact_match", cmd("grep -v '^$' ~/big-files.txt | tr -d ' ' | tr '\\n' ','"), rule(expected="archive.tar,dump.sql,video.bin,"))
task("calculator", "expression", "Use the calculator to work out (1234 + 5678) × 91 ÷ 7. What is the result?",
     [launch("galculator")], "number_match", {"type": "answer"}, rule(expected="89856"))

for domain, t in T:
    os.makedirs(f"{ROOT}/{domain}", exist_ok=True)
    json.dump(t, open(f"{ROOT}/{domain}/{t['id']}.json", "w"), indent=2, ensure_ascii=False)
    open(f"{ROOT}/{domain}/{t['id']}.json", "a").write("\n")
print(len(T), "tasks")
