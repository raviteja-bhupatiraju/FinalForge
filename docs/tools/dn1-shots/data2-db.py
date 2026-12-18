#!/usr/bin/env python3
"""The small databases of the data shots: data2-db.py DIR  ->  DIR/shop.db, shop-new.db (to compare with), archive.db (empty)."""
import os, random, sqlite3, sys

d = sys.argv[1]
os.makedirs(d, exist_ok=True)
random.seed(7)

SHOP = """
CREATE TABLE customers (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  city TEXT,
  email TEXT,
  born INTEGER
);
CREATE TABLE orders (
  id INTEGER PRIMARY KEY,
  customer_id INTEGER NOT NULL REFERENCES customers(id),
  placed TEXT,
  total REAL
);
CREATE TABLE order_items (
  order_id INTEGER NOT NULL REFERENCES orders(id),
  line INTEGER NOT NULL,
  sku TEXT,
  qty INTEGER,
  PRIMARY KEY (order_id, line)
);
CREATE INDEX customers_lower_name ON customers (lower(name));
CREATE INDEX customers_recent ON customers (born DESC, city) WHERE born > 1990;
CREATE INDEX orders_customer ON orders (customer_id);
CREATE VIEW customer_totals AS
  SELECT c.id, c.name, count(o.id) AS orders, coalesce(sum(o.total), 0) AS revenue
  FROM customers c LEFT JOIN orders o ON o.customer_id = c.id GROUP BY c.id, c.name;
CREATE TRIGGER customers_email_lower AFTER INSERT ON customers WHEN new.email IS NOT NULL
BEGIN
  UPDATE customers SET email = lower(new.email) WHERE id = new.id;
END;
"""

def fill(con):
    cities = ["Turin", "Lyon", "Oslo", "Berlin", "Porto"]
    names = ["Ada", "Boris", "Carla", "Dmitri", "Elena", "Farid", "Greta", "Hugo", "Ines", "Jonas", "Klara", "Luca", "Mira", "Nils", "Olga", "Pavel", "Rosa", "Sven", "Tara", "Ugo"]
    for i in range(1, 41):
        n = names[i % len(names)] + " " + chr(65 + i % 26) + "."
        con.execute("INSERT INTO customers VALUES (?,?,?,?,?)", (i, n, cities[i % 5], f"{n.split()[0].lower()}{i}@example.com", 1960 + (i * 7) % 45))
    for o in range(1, 201):
        con.execute("INSERT INTO orders VALUES (?,?,?,?)", (o, random.randint(1, 40), f"2026-{random.randint(1, 9):02d}-{random.randint(1, 28):02d}", round(random.uniform(20, 900), 2)))
        for line in range(1, random.randint(2, 4)):
            con.execute("INSERT INTO order_items VALUES (?,?,?,?)", (o, line, f"SKU-{random.randint(100, 140)}", random.randint(1, 12)))

for name, extra in (("shop.db", ""), ("shop-new.db", """
DROP INDEX customers_recent;
CREATE INDEX customers_city ON customers (city);
DROP VIEW customer_totals;
CREATE VIEW customer_totals AS SELECT c.id, c.name, count(o.id) AS orders FROM customers c LEFT JOIN orders o ON o.customer_id = c.id GROUP BY c.id, c.name;
CREATE VIEW big_orders AS SELECT * FROM orders WHERE total > 500;
DROP TRIGGER customers_email_lower;
CREATE TRIGGER customers_stamp AFTER INSERT ON customers BEGIN SELECT 1; END;
CREATE TABLE shippers (id INTEGER PRIMARY KEY, name TEXT NOT NULL, phone TEXT);
ALTER TABLE customers ADD COLUMN phone TEXT;
""")):
    p = os.path.join(d, name)
    if os.path.exists(p):
        os.remove(p)
    con = sqlite3.connect(p)
    con.executescript(SHOP)
    fill(con)
    con.executescript(extra)
    con.commit(); con.close()
p = os.path.join(d, "archive.db")
if os.path.exists(p):
    os.remove(p)
sqlite3.connect(p).close()
