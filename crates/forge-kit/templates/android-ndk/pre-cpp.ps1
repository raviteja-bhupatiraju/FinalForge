# The form's text as a header (pieces under 16 KB: MSVC refuses longer string literals).
New-Item -ItemType Directory -Force "$out\gen" | Out-Null
$rfm = [IO.File]::ReadAllText("$PSScriptRoot\src\unit1.rfm")
$h = "static const char* const unit1_rfm =`n"
for ($i = 0; $i -lt $rfm.Length; $i += 8000) { $h += 'R"RFM(' + $rfm.Substring($i, [Math]::Min(8000, $rfm.Length - $i)) + ')RFM"' + "`n" }
[IO.File]::WriteAllText("$out\gen\unit1_rfm.h", $h + ";`n")
