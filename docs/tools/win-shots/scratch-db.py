"""The Scratch database of the Compare Data shot: scratch-db.py HARBORFOODS.DB SCRATCH.DB

A copy of customers with one row missing, one extra and two cities changed (what Compare Data finds)."""
import sqlite3
import sys

src, dst = sqlite3.connect(sys.argv[1]), sqlite3.connect(sys.argv[2])
dst.execute(src.execute("select sql from sqlite_master where name='customers'").fetchone()[0])
rows = src.execute("select * from customers").fetchall()
cols = [c[1] for c in src.execute("pragma table_info(customers)")]
ci = cols.index("city")
out = []
for i, r in enumerate(rows):
    if i == 2:
        continue
    r = list(r)
    if i in (4, 5):
        r[ci] = "Nowhere"
    out.append(r)
extra = list(rows[0])
extra[0], extra[1] = "ZZZZZ", "Extra Co"
out.append(extra)
dst.executemany("insert into customers values (%s)" % ",".join("?" * len(cols)), out)
dst.commit()
