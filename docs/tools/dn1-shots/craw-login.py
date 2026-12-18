# Writes the Craw login sample (what New Items makes) into a folder: craw-login.py DIR [craw_forms.rs]
import re, sys, os
src = open(os.path.expanduser(sys.argv[2]) if len(sys.argv) > 2 else '/mnt/c/code/RustStudio/ide/langs/craw/src/lang/craw_forms.rs', encoding='utf8').read()
d = sys.argv[1]
os.makedirs(d, exist_ok=True)
m = re.search(r'pub const LOGIN_FORM: &str = "((?:[^"\\]|\\.)*)";', src)
BS = chr(92)
form = m.group(1).replace(BS + 'n', '\n').replace(BS + '"', '"').replace(BS + BS, BS)
m = re.search(r'pub const LOGIN_MAIN: &str = r#"(.*?)"#;', src, re.S)
open(d + '/main.crawform', 'w', encoding='utf8', newline='\n').write(form)
open(d + '/main.craw', 'w', encoding='utf8', newline='\n').write(m.group(1))
toml = '# A Craw project: Final Forge builds `entry` with `craw build` and runs it.\n[project]\nname = "login"\nentry = "main.craw"\n'
open(d + '/craw.toml', 'w', encoding='utf8', newline='\n').write(toml)
