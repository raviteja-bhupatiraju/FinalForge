<#
.SYNOPSIS
  Re-takes the help's screenshots natively on Windows (see README.md beside this file).

.PARAMETER Only
  Names of the shots to take (default: all), e.g. -Only start-page,ide-overview

.PARAMETER Out
  Where the PNGs go (default: docs\src\images).

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File docs\tools\win-shots\shots.ps1 -Only start-page
#>
param([string[]]$Only = @(), [string]$Out = "", [string]$Ide = "", [string]$ProjRoot = "C:\Projects")

if ($Only.Count -eq 1 -and $Only[0].Contains(",")) { $Only = $Only[0].Split(",") }
$script:Ide = $Ide; $script:ProjRoot = $ProjRoot
if ($Out) { $script:Out = $Out; New-Item -ItemType Directory -Force $Out | Out-Null }
. (Join-Path $PSScriptRoot "lib.ps1")

function Want([string[]]$names) { if ($Only.Count -eq 0) { return $true }; foreach ($n in $names) { if ($Only -contains $n) { return $true } }; return $false }
$projects = New-Object System.Collections.ArrayList
function Proj([string]$p) { [void]$projects.Add((Split-Path $p -Leaf)); return $p }

# The To Do demo (a git repository: the Source Control shots need its history), CCL named by this repository.
function Demo-Copy {
    $dst = Join-Path $ProjRoot "todo"
    Move-Aside $dst
    $from = Join-Path $Repo "samples\todo"
    $demo = "C:\code\demos\todo"
    if (Test-Path (Join-Path $demo ".git")) { $from = $demo }
    New-Item -ItemType Directory -Force $dst | Out-Null
    # Not .forge (the saved tabs and breakpoints) or target.
    Get-ChildItem $from -Force | Where-Object { $_.Name -notin ".forge", "target" } | Copy-Item -Destination $dst -Recurse -Force
    $toml = Join-Path $dst "Cargo.toml"
    $repoFwd = $Repo -replace '\\', '/'
    Write-Utf8 $toml ((Get-Content $toml -Raw).Replace("C:/code/RustStudio", $repoFwd).Replace('path = "../..', "path = `"$repoFwd"))
    if (Test-Path (Join-Path $dst ".git")) { & git -C $dst update-index --skip-worktree Cargo.toml 2>$null }
    return (Proj $dst)
}

# The document area (tabs and editor) of a 1400 x 920 IDE window, in logical pixels of the captured area (menu bar
# included): x, y, w, h.
$DOC = @(344, 48, 838, 868)
$SQLPANE = @(344, 600, 838, 318)   # the bottom pane under the SQL editor
$LIVE = @(364, 89, 556, 408)       # the designed form of the live-data shots
$QB = @(0, 44, 1400, 896)          # the query tab in Zen mode, under the menu and tool bars

try {
# ---- the Start page --------------------------------------------------------------------------------------------------
if (Want "start-page") {
    $p = Proj (Copy-Sample "todo" "Demo")
    Start-Ide $p | Out-Null
    Send "exec Start Page" 5000
    Snap "Final Forge" "start-page-full"
    Snap "Final Forge" "start-page" -Crop 344, 48, 832, 868
    Stop-Ide
}

# ---- the To Do sample in the designer ----------------------------------------------------------------------------------
if (Want "ide-overview", "object-inspector-events", "anchors", "form-as-text", "new-items", "preview-form") {
    $p = Proj (Copy-Sample "todo")
    Start-Ide $p | Out-Null
    Start-Sleep 2
    if (Want "ide-overview") { Send "select AddButton"; Snap "Final Forge" "ide-overview" }
    if (Want "object-inspector-events") { Send "select AddButton"; Send "events"; Snap "Final Forge" "object-inspector-events"; Send "properties" }
    if (Want "anchors") { Send "select TaskEdit"; Snap "Final Forge" "anchors" }
    if (Want "form-as-text") { Send "exec View Form as Text" 2500; Snap "Final Forge" "form-as-text"; Send "exec View Form as Text" }
    if (Want "preview-form") { Send "exec Preview Form" 3000; Snap "To Do" "preview-form" -Smallest; Send "key Escape" }
    if (Want "new-items") { Send "exec New Items" 2500; Snap "New Items" "new-items"; Send "key Escape" }
    Stop-Ide
}

if (Want "designer-gallery") {
    $p = Proj (Copy-Sample "gallery")
    Start-Ide $p | Out-Null
    Start-Sleep 4
    Send "select Pages"; Snap "Final Forge" "designer-gallery"
    Stop-Ide
}

if (Want "class-diagram") {
    $p = Proj (Copy-Sample "docs-gen" "docs-gen" (Join-Path $Repo "docs\gen"))
    Start-Ide $p | Out-Null
    Send "edit src\components.rs 1" 3000
    Send "exec Class Diagram" 8000
    Snap "Final Forge" "class-diagram"
    Stop-Ide
}

# ---- the look: dark theme, Modern Look, Craw forms -----------------------------------------------------------------------
if (Want "ide-dark") {
    $p = Demo-Copy
    Start-Ide $p -Theme dark | Out-Null
    Send "edit src\main_form.rs 131" 4000
    Snap "Final Forge" "ide-dark"
    Stop-Ide
}

if (Want "modern-look-designer") {
    $p = Proj (Copy-Sample "todo")
    Start-Ide $p | Out-Null
    Send "select Form"; Send "set Caption Settings"; Send "set Backdrop bdMica"; Send "set CaptionColor clAccent" 2000
    Snap "Final Forge" "modern-look-full"
    Snap "Final Forge" "modern-look-designer" -Crop 360, 72, 462, 110
    Stop-Ide
}

if (Want "craw-form-designer", "craw-form-handler") {
    $dst = Proj (Join-Path $ProjRoot "login")
    Move-Aside $dst
    & python (Join-Path $PSScriptRoot "..\dn1-shots\craw-login.py") $dst (Join-Path $Repo "crates\forge-lang-craw\src\lang\craw_forms.rs")
    Start-Ide $dst | Out-Null
    Send "edit main.crawform 1" 5000
    if (Want "craw-form-designer") { Snap "Final Forge" "craw-form-designer" }
    if (Want "craw-form-handler") { Send "select CancelButton"; Send "events"; Send "handler OnDblClick" 4000; Snap "Final Forge" "craw-form-handler" }
    Stop-Ide
}

# ---- the editor ----------------------------------------------------------------------------------------------------------
if (Want "code-editor") {
    $p = Demo-Copy
    Start-Ide $p | Out-Null
    Send "edit src\main_form.rs 131" 4000
    Snap "Final Forge" "code-editor-full"
    Snap "Final Forge" "code-editor" -Crop $DOC[0], $DOC[1], $DOC[2], 680
    Stop-Ide
}

if (Want "code-editor-polish") {
    $lines = @("use std::collections::HashMap;", "", "/// What the shop has in stock: name to (count, price).", "pub struct Inventory {",
        "    items: HashMap<String, (u32, f64)>,", "}", "", "impl Inventory {", "    pub fn new() -> Self {",
        "        Inventory { items: HashMap::new() }", "    }", "", "    pub fn add(&mut self, name: &str, count: u32, price: f64) {",
        "        self.items.insert(name.to_string(), (count, price));", "    }", "", "    pub fn report(&self) -> Vec<String> {",
        "        let mut out = Vec::new();", "        for (name, (count, price)) in &self.items {")
    foreach ($i in 1..40) { $lines += "            out.push(format!(`"{name}: {count} x {price:.2} = {:.2}`", (*count as f64) * price.max($($i + 9).0)));  // step $i" }
    $lines += @("        }", "        out", "    }", "}", "", "fn main() {", "    let mut shop = Inventory::new();", "    shop.add(`"apple`", 3, 0.5);",
        "    println!(`"{:?}`", shop.report());", "}", "")
    $p = Proj (New-Project "inventory" @{ "Cargo.toml" = "[package]`nname = `"inventory`"`nversion = `"0.1.0`"`nedition = `"2024`"`n`n[dependencies]`n"; "src\main.rs" = ($lines -join "`n") })
    Start-Ide $p -Settings @("feature.editor.word_wrap=true", "feature.editor.bracket_colors=true") | Out-Null
    Send "edit src\main.rs 38" 4000; Send "key Home" 1000
    Snap "Final Forge" "code-editor-polish-full"
    Snap "Final Forge" "code-editor-polish" -Crop $DOC[0], $DOC[1], $DOC[2], 680
    Stop-Ide
}

if (Want "search-view") {
    $p = Proj (New-Project "search-demo" @{
        "Cargo.toml" = "[package]`nname = `"search-demo`"`nversion = `"0.1.0`"`nedition = `"2024`"`n`n[dependencies]`n"
        "src\main.rs" = "fn main() {`n    run();`n    println!(`"run twice`");`n}`n`nfn run() {`n    let running = true;`n}`n"
        "src\lib.rs" = "//! The library.`n`n/// Does the work: run it from main or from a test.`npub fn run_all() {`n    // run everything, then run the checks`n    let runs = 3;`n}`n"
        "docs\notes.md" = "# Notes`n`nRun the program.`nThen run it again.`n" })
    Start-Ide $p -Settings @("feature.layout.edit.sizes=330,340,220,222,252") -Profile { param($d) Seed-Mcp $d } | Out-Null
    Wait-Mcp | Out-Null
    Send "edit src\main.rs 1" 3000
    Send "exec Find in Files" 4000
    Dump-Tree "search"
    Ui-Type "Search" "Text" "run" "window"; Ui-Key "Return"; Start-Sleep 3
    Ui-Type "Replace" "Text" "go" "window"; Start-Sleep 2
    Snap "Final Forge" "search-view"
    Stop-Ide
}

# ---- first run: no project open ------------------------------------------------------------------------------------------
if (Want "first-run-start-page", "first-run-tour", "first-run-tour-run", "first-run-search-help") {
    $empty = Proj (New-Project "empty" @{})
    $help = Join-Path $Repo "installer\stage\help"
    if (-not (Test-Path $help)) { $help = Join-Path $Repo "docs\out\html" }
    Start-Ide "" -Settings @("feature.help.dir=$help") -Profile { param($d) Seed-Mcp $d } | Out-Null
    Wait-Mcp | Out-Null
    if (Want "first-run-start-page") { Snap "Final Forge" "first-run-start-page" }
    if (Want "first-run-tour", "first-run-tour-run") {
        Send "exec Product Tour" 2500
        foreach ($i in 1..7) { Click-Child "Tour" "Next" }
        if (Want "first-run-tour") { Snap "Final Forge" "first-run-tour" -With "Tour" }
        Click-Child "Tour" "Next"; Click-Child "Tour" "Next"
        if (Want "first-run-tour-run") { Snap "Final Forge" "first-run-tour-run" -With "Tour" }
        Click-Child "Tour" "Stop"
    }
    if (Want "first-run-search-help") {
        Send "exec Search Help" 2500
        Dump-Tree "searchhelp" "dialog"
        [void](Mcp "ui_type" @{ text = "breakpoint" }); Start-Sleep 2
        Snap "Search Help" "first-run-search-help"
        Close-Dialogs
    }
    Stop-Ide
}

if (Want "first-run-check-environment") {
    # The report shows where each tool was found: the user folder is reached through a drive letter (subst, for this
    # shot only), so no user name appears in it.
    $home0 = $env:USERPROFILE
    $letter = @("T:", "U:", "V:", "W:", "X:") | Where-Object { -not (Test-Path "$_\") } | Select-Object -First 1
    & subst.exe $letter $home0
    try {
        $path = ($env:PATH -split ";" | ForEach-Object { if ($_.StartsWith($home0, "OrdinalIgnoreCase")) { $letter + $_.Substring($home0.Length) } else { $_ } }) -join ";"
        $envs = @{ PATH = $path; USERPROFILE = "$letter\"; HOME = "$letter\"; CARGO_HOME = "$letter\.cargo"; RUSTUP_HOME = "$letter\.rustup"; GOPATH = "$letter\go" }
        Start-Ide "" -Env $envs -Profile { param($d) Seed-Mcp $d } | Out-Null
        Send "exec Check Environment" 15000
        Snap "Check Environment" "first-run-check-environment"
        Stop-Ide
    } finally { & subst.exe $letter /d }
}

# ---- source control ------------------------------------------------------------------------------------------------------
if (Want "source-control") {
    $p = Demo-Copy
    Start-Ide $p | Out-Null
    Send "edit src\main_form.rs 1" 3000
    Send "exec Source Control" 2000
    Send "exec Compare with Last Commit" 5000
    Snap "Final Forge" "source-control"
    Stop-Ide
}

# ---- the AI assistant, against a stand-in server (dn1-shots\mock-ai.py) ----------------------------------------------------
if (Want "ai-assistant", "ai-review", "ai-inline") {
    $mockPort = 27467
    $mock = Start-Process python -ArgumentList "`"$(Join-Path $PSScriptRoot '..\dn1-shots\mock-ai.py')`" $mockPort" -WindowStyle Hidden -PassThru
    try {
        Start-Sleep 2
        $p = Proj (New-Project "greeter" @{
            "Cargo.toml" = "[package]`nname = `"greeter`"`nversion = `"0.1.0`"`nedition = `"2024`"`n`n[dependencies]`n"
            "src\main.rs" = "fn greet(name: &str) -> String {`n    format!(`"Hello, {name}!`")`n}`n`nfn main() {`n    let names = [`"Ada`", `"Linus`"];`n    for n in names {`n        println!(`"{}`", `n    }`n}`n" })
        Start-Ide $p -Settings @("feature.ai.inline=true", "feature.layout.edit.sizes=400,340,220,222,252") -Profile { param($d) Seed-Mcp $d @("provider=custom", "api=openai",
            "base_url=http://127.0.0.1:$mockPort/v1", "model=mock-model", "key_env=", "auto_approve=true", "mode=ask", "max_tokens=4000") } | Out-Null
        Wait-Mcp | Out-Null
        Send "edit src\main.rs 8" 3000
        Send "exec AI Assistant" 2500
        Dump-Tree "ai"
        Ui-Type "Ask or tell" "Text" "Explain src/main.rs" "window"; Ui-Key "Return"; Start-Sleep 9
        Snap "Final Forge" "ai-assistant-full"
        Snap "Final Forge" "ai-assistant" -Crop $DOC
        if (Want "ai-review") {
            Ui-Click "New Chat" "PushButton"; Start-Sleep 1
            Ui-Type "Ask or tell" "Text" "Make greet shout" "window"; Ui-Key "Return"; Start-Sleep 9
            Dump-Tree "aireview"
            Snap "Final Forge" "ai-review-full"
            Snap "Final Forge" "ai-review" -Crop $DOC[0], $DOC[1], $DOC[2], 340
            Ui-Click "Reject All" "PushButton"; Start-Sleep 3
        }
        if (Want "ai-inline") {
            Send "edit src\main.rs 8:25" 2500
            Send "key Alt+\" 5000
            Snap "Final Forge" "ai-inline-full"
            Snap "Final Forge" "ai-inline" -Crop $DOC[0], $DOC[1], $DOC[2], 260
        }
        Stop-Ide
    } finally { if (-not $mock.HasExited) { Stop-Process -Id $mock.Id -Force } }
}

# ---- the Component Gallery in the Windows11 styles: the designer's Preview Form ----------------------------------------
if (Want "gallery-light", "gallery-dark") {
    $p = Proj (Copy-Sample "gallery")
    # The previewed form takes the IDE's theme: light, and dark (the Windows11 Dark style).
    foreach ($st in @(@("light", "gallery-light"), @("dark", "gallery-dark"))) {
        if (-not (Want $st[1])) { continue }
        Start-Ide $p -Theme $st[0] | Out-Null
        Start-Sleep 4
        Send "exec Preview Form" 7000
        Snap "CCL Component Gallery" $st[1] -Smallest
        Stop-Ide
    }
}

# ---- data: the Harbor Foods sample database ----------------------------------------------------------------------------
if (Want "data-viewer", "data-export", "data-stats", "data-mock", "data-transfer", "data-compare", "data-import", "data-diagram",
         "database-wizard", "use-data-module-dialog", "use-data-module-form", "live-data-light", "live-data-dark",
         "bindings-designer", "bindings-manager", "dashboard-light") {
    $dbDir = Proj (New-Project "data" @{ "people.csv" = "id,name,born,score,active`r`n1,Ada Lovelace,1815-12-10,9.5,true`r`n2,Alan Turing,1912-06-23,8,false`r`n3,`"Grace `"`"Amazing`"`" Hopper`",1906-12-09,,true`r`n" })
    $scratch = Join-Path $dbDir "scratch.db"
    $p = Proj (Copy-Sample "todo")
    $seed = { param($d) Seed-Mcp $d; Write-Utf8 (Join-Path $d "connections.toml") "[`"Scratch`"]`nengine = `"sqlite`"`nDatabaseName = `"$($scratch -replace '\\', '/')`"`n" }
    Start-Ide $p -Profile $seed | Out-Null
    Wait-Mcp | Out-Null
    Send "exec Add Sample Database" 3000
    # It is built in the foreground behind a small progress window: wait for that to go.
    $deadline = (Get-Date).AddMinutes(5)
    while ((Get-Date) -lt $deadline -and @(Ide-Windows | Where-Object { $_.W -lt 700 }).Count -gt 0) { Start-Sleep 2 }
    Wait-Mcp 120 | Out-Null
    Send "exec Database Explorer" 2000
    if (Want "data-viewer") {
        Send "dbselect Harbor Foods|customers" 1000
        Send "exec View and Edit the Data" 4500
        Snap "Final Forge" "data-viewer-full"; Snap "Final Forge" "data-viewer" -Crop $DOC; Send "exec Close Tab" 2000
    }
    if (Want "data-export") {
        Send "dbselect Harbor Foods|customers" 1000
        Send "exec Export Data" 3000
        Dump-Tree "export" "dialog"
        # The File box (it proposes a file in the user's Documents folder): the one whose value is a .csv path.
        $f = Ui-Nodes "dialog" | Where-Object { "$($_.role)" -eq "Text" -and "$($_.value)" -like "*.csv" } | Select-Object -First 1
        if ($f) { [void](Mcp "ui_type" @{ id = $f.id; text = "C:\Reports\customers.csv"; replace = $true }); Start-Sleep 1 }
        else { Write-Warning "data-export: no file box" }
        Snap "Export customers" "data-export"; Close-Dialogs; Start-Sleep 1
    }
    if (Want "data-stats") {
        Send "dbselect Harbor Foods|customers" 1000
        Send "exec Column Statistics of the Selected" 3500
        Snap "Statistics of customers" "data-stats"; Close-Dialogs; Start-Sleep 1
    }
    if (Want "data-mock") {
        Send "dbselect Harbor Foods|customers" 1000
        Send "exec Generate Test Data" 3000
        Snap "Generate Data" "data-mock"; Close-Dialogs; Start-Sleep 1
    }
    if (Want "data-transfer") {
        Send "dbselect Harbor Foods" 1000
        Send "exec Transfer Data" 3000
        Dump-Tree "transfer" "dialog"
        Ui-Key "Down"; Start-Sleep 3
        Snap "Transfer Data" "data-transfer"; Close-Dialogs; Start-Sleep 1
    }
    if (Want "data-compare") {
        $hf = Join-Path $script:Profile "Roaming\Final Forge\Samples\harborfoods.db"
        & python (Join-Path $PSScriptRoot "scratch-db.py") $hf $scratch
        Send "dbselect Harbor Foods|customers" 1000
        Send "exec Compare the Data of the Selected" 3000
        Dump-Tree "compare" "dialog"
        Ui-Key "Down"; Start-Sleep 4
        Ui-Click "Compare" "PushButton" "dialog"; Start-Sleep 4
        Snap "Compare Data" "data-compare"; Close-Dialogs; Start-Sleep 1
    }
    if (Want "data-import") {
        Send "dbselect Harbor Foods" 1000
        Send "exec Import Data" 3000
        Dump-Tree "import" "dialog"
        [void](Mcp "ui_type" @{ text = (Join-Path $dbDir "people.csv") }); Ui-Key "Tab"; Start-Sleep 1
        Ui-Click "Read" "PushButton" "dialog"; Start-Sleep 4
        Snap "Import Data" "data-import"; Close-Dialogs; Start-Sleep 1
    }
    if (Want "data-diagram") {
        Send "dbselect Harbor Foods" 1000
        Send "exec Show the Data Diagram" 10000
        Snap "Final Forge" "data-diagram-full"; Snap "Final Forge" "data-diagram" -Crop $DOC; Send "exec Close Tab" 2000
    }
    if (Want "database-wizard") {
        Send "exec Connect to Database" 3000
        Dump-Tree "wizard" "dialog"
        Ui-Click "Next" "PushButton" "dialog"; Start-Sleep 4
        Snap "Connect to Database" "database-wizard"
        Close-Dialogs; Start-Sleep 1
    }
    if (Want "use-data-module-dialog", "use-data-module-form") {
        Send "saveall" 2000
        Send "exec New Form" 4000
        Send "exec Use Data Module" 3500
        Dump-Tree "usedm" "dialog"
        Ui-Click "DataModule1" "" "dialog"
        Snap "Use Data Module" "use-data-module-dialog"
        [void](Mcp "answer_dialog" @{ button = "OK" }); Start-Sleep 2
        Send "new DBGrid 20 20" 2500
        Send "set DataSource DataModule1.CustomersSource" 2000
        Send "set Align alClient" 1500
        Send "saveall" 2000
        Send "open $p\src\datamodule1.rfm" 4000; Send "select CustomersTable" 1000; Send "set Active True" 2500; Send "saveall" 2000
        Send "open $p\src\unit1.rfm" 4500
        Send "select form" 800; Send "set Caption Customers" 1500; Send "select form" 800; Send "props" 400
        Send "key Shift+Alt+F11" 1500
        Snap "Final Forge" "use-data-module-form"
    }
    if (Want "live-data-light", "live-data-dark", "bindings-designer", "bindings-manager") {
        Send "saveall" 1500
        Copy-Item (Join-Path $PSScriptRoot "..\dn1-shots\data1-live.rfm") (Join-Path $p "src\live.rfm")
        Send "open $p\src\live.rfm" 6000
        Send "select form" 1000; Send "props" 400
        Snap "Final Forge" "live-data-light-full"; Snap "Final Forge" "live-data-light" -Crop $LIVE
        Send "exec Dark" 3500; Send "select form" 1000
        Snap "Final Forge" "live-data-dark-full"; Snap "Final Forge" "live-data-dark" -Crop $LIVE
        Send "exec Light" 3500
        Send "exec Bindings Designer" 4500
        Snap "Final Forge" "bindings-designer-full"; Snap "Final Forge" "bindings-designer" -Crop $DOC
        Send "select NameLabel" 800; Send "bind Caption CustomersSource nickname" 1500
        Send "exec Bindings Manager" 6000
        Snap "Bindings Manager" "bindings-manager"
        Close-Dialogs; Start-Sleep 1
    }
    if (Want "dashboard-light") {
        Send "saveall" 1500
        $g = Proj (Copy-Sample "gallery")
        Send "open $g\src\gallery_form.rfm" 12000
        Send "select DashboardPage" 800; Send "set Visible True" 1500
        Send "select Pages" 800; Send "set ActivePage CategoryTab6" 2500
        Send "select SubPages6" 800; Send "set ActivePage DashboardPage" 3500
        Send "exec Preview Form" 7000
        Snap "CCL Component Gallery" "dashboard-full" -Smallest
        Snap "CCL Component Gallery" "dashboard-light" -Smallest -Crop 168, 138, 1000, 712
        Ui-Key "Escape"
    }
    Stop-Ide
}

# ---- data: SQL editor, query builder, database designer (three small SQLite databases: dn1-shots\data2-db.py) ----------
$data2 = "sql-editor", "sql-editor-running", "sql-editor-canceled", "sql-editor-completion", "query-builder", "query-builder-run",
         "query-builder-more", "query-builder-join", "dbdesigner-index-options", "dbdesigner-rebuild-script", "dbdesigner-compare",
         "dbdesigner-views-compare", "dbdesigner-diagram", "dbdesigner-create-script", "dbdesigner-copy-table", "dbdesigner-table",
         "dbdesigner-preview"
if (Want $data2) {
    $dbs = Proj (New-Project "shop-db" @{})
    & python (Join-Path $PSScriptRoot "..\dn1-shots\data2-db.py") $dbs
    $conns = "# Connection definitions`n" + (@(@("Shop", "shop.db"), @("Shop New", "shop-new.db"), @("Archive", "archive.db")) | ForEach-Object {
        "`n[`"$($_[0])`"]`nengine = `"sqlite`"`nDatabaseName = `"$((Join-Path $dbs $_[1]) -replace '\\', '/')`"`n" }) -join ""
    $seed = { param($d) Seed-Mcp $d; Write-Utf8 (Join-Path $d "connections.toml") $conns }
    function Shop-Ide {
        $p = Proj (New-Project "shop" @{
            "Orders by city.sql" = "-- Orders per city`nSELECT c.city, count(*) AS orders, round(sum(o.total), 2) AS revenue`nFROM customers c`nJOIN orders o ON o.customer_id = c.id`nGROUP BY c.city`nORDER BY revenue DESC;`n`nselect * from customers where id < :limit;`n"
            "Endless.sql" = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n)`nSELECT count(*) FROM n;`n"
            "Complete.sql" = "select c from customers c`n" })
        Start-Ide $p -Profile $seed | Out-Null
        Wait-Mcp | Out-Null
        Send "exec Database Explorer" 1500
    }
    function Choose-Conn([string]$name) { Send "exec SQL: Choose the Connection" 2500; Send "type $name" 900; Send "key Return" 1800 }
    function Expand-Shop { Ui-Click "Shop" "OutlineItem" -Double; Ui-Key "Right"; Start-Sleep 2 }
    function Design-Table([string]$t) { Ui-Click $t "OutlineItem"; Send "exec Design the Selected Table" 4000 }

    if (Want "sql-editor", "sql-editor-running", "sql-editor-canceled", "sql-editor-completion") {
        Shop-Ide
        if (Want "sql-editor") {
            Send "edit Orders by city.sql 2" 3000; Choose-Conn "Shop"
            Send "exec SQL: Run Statement" 4000
            Snap "Final Forge" "sql-editor"
        }
        if (Want "sql-editor-running", "sql-editor-canceled") {
            Send "edit Endless.sql 1" 3000; Choose-Conn "Shop"
            Send "exec SQL: Run Statement" 3500
            Snap "Final Forge" "sql-editor-running-full"
            Snap "Final Forge" "sql-editor-running" -Crop $SQLPANE
            Send "exec SQL: Cancel" 2500
            Snap "Final Forge" "sql-editor-canceled" -Crop $SQLPANE
        }
        if (Want "sql-editor-completion") {
            Send "edit Complete.sql 1:9" 3000; Choose-Conn "Shop"; Send "edit Complete.sql 1:9" 1500
            Send "type ." 3000
            Snap "Final Forge" "sql-editor-completion" -Popups
            Send "key Escape" 500
        }
        Stop-Ide
    }
    # A query of customers, orders and order_items on Shop, in Zen mode (the editor takes the whole window).
    function Query-Ide {
        Shop-Ide
        Ui-Click "Shop" "OutlineItem"
        Send "exec Query Editor" 3500
        foreach ($t in "customers", "orders", "order_items") { Send "exec Query Builder: Add a Table" 1500; Send "type $t" 900; Send "key Return" 1800 }
        Send "exec Zen" 2500
        Send "exec Query Builder: Fit the Diagram" 1500
    }
    if (Want "query-builder", "query-builder-run", "query-builder-more") {
        Query-Ide
        if (Want "query-builder") { Snap "Final Forge" "query-builder" -Crop $QB }
        if (Want "query-builder-run") {
            Send "exec Query Builder: Run the Query" 4000
            Snap "Final Forge" "query-builder-run" -Crop $QB
        }
        # A menu runs a native loop that only the real mouse ends: it is the last thing this IDE does.
        if (Want "query-builder-more") {
            $id = Ui-Find "More" "PushButton"
            if ($id) { Mcp-Bg "ui_click" @{ id = $id }; Start-Sleep 1.5; Snap "Final Forge" "query-builder-more" -Popups -Crop 6, 106, 380, 362 }
        }
        Stop-Ide
    }
    if (Want "query-builder-join") {
        Query-Ide
        Mcp-Bg "ui_click" @{ x = 850; y = 189; button = "right" }; Start-Sleep 1.5   # the join line of orders and order_items
        Snap "Final Forge" "query-builder-join-full" -Popups
        Snap "Final Forge" "query-builder-join" -Popups -Crop 780, 180, 470, 200
        Stop-Ide
    }
    if (Want "dbdesigner-table", "dbdesigner-preview") {
        Shop-Ide; Expand-Shop
        Design-Table "customers"
        Dump-Tree "ddtable" "dialog"
        $cell = Ui-Find "city" "Cell" "dialog"
        if ($cell) { Click-At-Node $cell; Send "type town" 800; Send "key Return" 1000 }
        Ui-Click "DDL" "PageTab" "dialog"
        Snap "Design Table" "dbdesigner-table"
        if (Want "dbdesigner-preview") {
            Ui-Click "Review and Apply" "PushButton" "dialog" -Bg; Start-Sleep 2
            Snap "Apply to Shop" "dbdesigner-preview"
        }
        Stop-Ide
    }
    if (Want "dbdesigner-index-options") {
        Shop-Ide; Expand-Shop
        Design-Table "customers"
        Ui-Click "Indexes" "PageTab" "dialog"
        Snap "Design Table" "dbdesigner-index-options"
        Stop-Ide
    }
    if (Want "dbdesigner-rebuild-script") {
        Shop-Ide; Expand-Shop
        Design-Table "customers"
        $cell = Ui-Find "born" "Cell" "dialog"
        if ($cell) { Click-At-Node $cell }
        Ui-Click "Move Column Up" "PushButton" "dialog"; Ui-Click "Move Column Up" "PushButton" "dialog"
        Ui-Click "DDL" "PageTab" "dialog"
        Snap "Design Table" "dbdesigner-rebuild-script"
        Stop-Ide
    }
    if (Want "dbdesigner-compare", "dbdesigner-views-compare") {
        Shop-Ide; Expand-Shop
        Ui-Click "Shop" "OutlineItem"; Send "exec Compare Schemas" 4000
        Dump-Tree "compare" "dialog"
        $cb = Ui-Find "combobox" "ComboBox" "dialog" 1
        if ($cb) { [void](Mcp "ui_type" @{ id = $cb; text = "Shop New"; replace = $true }) }
        Start-Sleep 1; Ui-Click "Compare" "PushButton" "dialog"; Start-Sleep 3
        Snap "Compare Schemas" "dbdesigner-views-compare"
        # Five of the eight: the view and the new trigger left out.
        foreach ($d in "Create view big_orders", "Change the query of view", "Create trigger customers_stamp") { Ui-Click $d "CheckButton" "dialog" }
        Start-Sleep 2
        Snap "Compare Schemas" "dbdesigner-compare"
        Stop-Ide
    }
    if (Want "dbdesigner-create-script") {
        Shop-Ide; Expand-Shop
        Ui-Click "Shop" "OutlineItem"; Send "exec Create Script of the Selected" 3500
        $cb = Ui-Find "combobox" "ComboBox" "dialog"
        if ($cb) { [void](Mcp "ui_type" @{ id = $cb; text = "PostgreSQL"; replace = $true }) }
        Mcp-Bg "answer_dialog" @{ button = "OK" }; Start-Sleep 3
        Send "exec Zen" 2500
        Snap "Final Forge" "dbdesigner-create-script-full"
        Snap "Final Forge" "dbdesigner-create-script" -Crop 0, 44, 1400, 700
        Stop-Ide
    }
    if (Want "dbdesigner-copy-table") {
        Shop-Ide; Expand-Shop
        Ui-Click "customers" "OutlineItem"; Send "exec Copy the Selected Table to Another" 3500
        Snap "Copy Table" "dbdesigner-copy-table"
        Stop-Ide
    }
    if (Want "dbdesigner-diagram") {
        Shop-Ide; Expand-Shop
        Ui-Click "Shop" "OutlineItem"; Send "exec Edit the Schema Diagram" 5000
        Dump-Tree "diagram" "dialog"
        # A new table shipments with a column order_id (the guide's foreign key is a drag, which nothing here can do).
        Ui-Click "Add Table" "PushButton" "dialog" -Bg
        [void](Mcp "answer_dialog" @{ text = "shipments"; button = "OK" }); Start-Sleep 2
        [void](Mcp "ui_click" @{ x = 70; y = 357 }); Start-Sleep 1   # the new table's title (it is drawn, not a control)
        Ui-Click "Add Column" "PushButton" "dialog" -Bg
        [void](Mcp "answer_dialog" @{ text = "order_id integer"; button = "OK" }); Start-Sleep 2
        Dump-Tree "diagram2" "dialog"
        Snap "Schema Diagram" "dbdesigner-diagram"
        Stop-Ide
    }
}
}
finally {
    Stop-Ide
    Show-Cleanup @($projects)
}
Write-Host "Shots are in $script:Out"
