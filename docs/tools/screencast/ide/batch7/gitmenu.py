#!/usr/bin/env python3
"""Replace `menu: Git > [Submenu >] Item` steps by the clicks they stand for (the OCR-driven `menu:` step is slow when dn1 is busy).
Coordinates measured on the 1600x900 desktop with the Git menu open.   usage: gitmenu.py chapter.cast ..."""
import re, sys
TOP = {"Source Control": 44, "Remote": 67, "Merge and Rebase": 90, "Stash and Tags": 113, "Commit": 137, "Stage All Changes": 160, "Unstage All": 183,
       "Refresh": 206, "Sync Changes": 230, "Pull": 253, "Push": 276, "Fetch": 299, "Switch Branch...": 323, "New Branch...": 346, "Delete Branch...": 369,
       "Compare with Last Commit": 393, "Next Change": 416, "Previous Change": 439, "Toggle Blame": 463, "File History": 486, "Show Log": 509,
       "Initialize Repository": 533}
SUB = {"Remote": (830, {"Publish Branch": 67, "Pull (Rebase)": 90, "Pull (Merge)": 113, "Cancel Git Operation": 137, "Clone Repository...": 161}),
       "Merge and Rebase": (850, {"Merge Branch...": 90, "Rebase onto Branch...": 113, "Abort Merge or Rebase": 136, "Cherry-pick Commit...": 160, "Revert Commit...": 183,
                                  "Undo Last Commit": 206, "Next Conflict": 230, "Accept Current Change": 253, "Accept Incoming Change": 276, "Accept Both Changes": 299}),
       "Stash and Tags": (830, {"Stash Changes...": 113, "Pop Stash...": 136, "Apply Stash...": 159, "Drop Stash...": 182, "Create Tag...": 206})}
def rep(m):
    parts = [x.strip() for x in m.group(1).split(">")]
    if len(parts) == 1 and parts[0] in TOP:
        return f"click: 461 21\npause: 0.8\nmove: 461 {TOP[parts[0]]}\nclick: 520 {TOP[parts[0]]}"
    if len(parts) == 2 and parts[0] in SUB and parts[1] in SUB[parts[0]][1]:
        x, items = SUB[parts[0]]; py = TOP[parts[0]]
        return f"click: 461 21\npause: 0.8\nmove: 461 {py}\nclick: 520 {py}\npause: 0.8\nmove: {x} {py}\nclick: {x} {items[parts[1]]}"
    return m.group(0)
for p in sys.argv[1:]:
    s = open(p).read()
    s = re.sub(r"^menu: Git > ([^=\n]+?)\s*$", rep, s, flags=re.M)
    open(p, "w").write(s)
