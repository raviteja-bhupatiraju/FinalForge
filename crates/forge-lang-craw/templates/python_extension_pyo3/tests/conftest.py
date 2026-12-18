"""Makes `import craw_ext` find the module that scripts/build.sh put in dist/."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "dist"))
