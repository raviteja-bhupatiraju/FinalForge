-- Harbor Foods sample database for Final Forge (SQLite).
-- Harbor Foods is a fictional sample database written for Final Forge; all names and data are invented.
-- Orders, products, customers and employees of a small food wholesaler:
-- 13 tables, foreign keys (one self-reference), composite keys, CHECK
-- constraints, indexes, views and triggers.  All data is made up and
-- generated the same way every time.

CREATE TABLE regions (
  region_id   INTEGER PRIMARY KEY,
  region_name TEXT NOT NULL UNIQUE
);

CREATE TABLE territories (
  territory_id   TEXT PRIMARY KEY,
  territory_name TEXT NOT NULL,
  region_id      INTEGER NOT NULL REFERENCES regions (region_id)
);

CREATE TABLE employees (
  employee_id INTEGER PRIMARY KEY,
  last_name   TEXT NOT NULL,
  first_name  TEXT NOT NULL,
  title       TEXT,
  birth_date  TEXT,
  hire_date   TEXT NOT NULL,
  city        TEXT,
  country     TEXT,
  reports_to  INTEGER REFERENCES employees (employee_id),
  CHECK (birth_date IS NULL OR hire_date > birth_date)
);

CREATE TABLE employee_territories (
  employee_id  INTEGER NOT NULL REFERENCES employees (employee_id),
  territory_id TEXT NOT NULL REFERENCES territories (territory_id),
  PRIMARY KEY (employee_id, territory_id)
);

CREATE TABLE categories (
  category_id   INTEGER PRIMARY KEY,
  category_name TEXT NOT NULL UNIQUE,
  description   TEXT
);

CREATE TABLE suppliers (
  supplier_id  INTEGER PRIMARY KEY,
  company_name TEXT NOT NULL,
  contact_name TEXT,
  city         TEXT,
  country      TEXT,
  phone        TEXT
);

CREATE TABLE products (
  product_id        INTEGER PRIMARY KEY,
  product_name      TEXT NOT NULL,
  supplier_id       INTEGER NOT NULL REFERENCES suppliers (supplier_id),
  category_id       INTEGER NOT NULL REFERENCES categories (category_id),
  quantity_per_unit TEXT,
  unit_price        NUMERIC NOT NULL CHECK (unit_price >= 0),
  units_in_stock    INTEGER NOT NULL DEFAULT 0 CHECK (units_in_stock >= 0),
  reorder_level     INTEGER NOT NULL DEFAULT 0,
  discontinued      INTEGER NOT NULL DEFAULT 0 CHECK (discontinued IN (0, 1))
);

CREATE TABLE shippers (
  shipper_id   INTEGER PRIMARY KEY,
  company_name TEXT NOT NULL,
  phone        TEXT
);

CREATE TABLE customer_segments (
  segment_id  TEXT PRIMARY KEY,
  description TEXT NOT NULL
);

CREATE TABLE customers (
  customer_id  TEXT PRIMARY KEY,
  company_name TEXT NOT NULL,
  contact_name TEXT,
  city         TEXT,
  country      TEXT NOT NULL,
  phone        TEXT,
  segment_id   TEXT REFERENCES customer_segments (segment_id)
);

CREATE TABLE orders (
  order_id      INTEGER PRIMARY KEY,
  customer_id   TEXT NOT NULL REFERENCES customers (customer_id),
  employee_id   INTEGER NOT NULL REFERENCES employees (employee_id),
  shipper_id    INTEGER NOT NULL REFERENCES shippers (shipper_id),
  order_date    TEXT NOT NULL,
  required_date TEXT,
  shipped_date  TEXT,
  freight       NUMERIC NOT NULL DEFAULT 0 CHECK (freight >= 0),
  ship_country  TEXT,
  order_total   NUMERIC NOT NULL DEFAULT 0,
  CHECK (shipped_date IS NULL OR shipped_date >= order_date)
);

CREATE TABLE order_details (
  order_id   INTEGER NOT NULL REFERENCES orders (order_id) ON DELETE CASCADE,
  product_id INTEGER NOT NULL REFERENCES products (product_id),
  unit_price NUMERIC NOT NULL CHECK (unit_price >= 0),
  quantity   INTEGER NOT NULL CHECK (quantity > 0),
  discount   REAL NOT NULL DEFAULT 0 CHECK (discount >= 0 AND discount <= 1),
  PRIMARY KEY (order_id, product_id)
);

CREATE TABLE product_price_history (
  history_id INTEGER PRIMARY KEY AUTOINCREMENT,
  product_id INTEGER NOT NULL REFERENCES products (product_id),
  old_price  NUMERIC NOT NULL,
  new_price  NUMERIC NOT NULL,
  changed_at TEXT NOT NULL
);

CREATE INDEX idx_territories_region    ON territories (region_id);
CREATE INDEX idx_employees_reports_to  ON employees (reports_to);
CREATE INDEX idx_products_category     ON products (category_id);
CREATE INDEX idx_products_supplier     ON products (supplier_id);
CREATE INDEX idx_customers_country     ON customers (country);
CREATE INDEX idx_orders_customer       ON orders (customer_id);
CREATE INDEX idx_orders_employee       ON orders (employee_id);
CREATE INDEX idx_orders_date           ON orders (order_date);
CREATE INDEX idx_order_details_product ON order_details (product_id);

-- #include harborfoods-data.sql

-- 250 orders over about two years, one to four lines each (all made from
-- arithmetic on the order number, so the data is the same every time).
WITH RECURSIVE seq (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM seq WHERE i < 250),
  cust AS (SELECT customer_id, country, row_number() OVER (ORDER BY customer_id) - 1 AS n FROM customers)
INSERT INTO orders (order_id, customer_id, employee_id, shipper_id, order_date, required_date, shipped_date, freight, ship_country)
SELECT seq.i, cust.customer_id, 1 + (seq.i * 5) % 9, 1 + seq.i % 3,
       date('2024-01-01', '+' || ((seq.i * 3) % 700) || ' days'),
       date('2024-01-01', '+' || ((seq.i * 3) % 700 + 14) || ' days'),
       CASE WHEN seq.i % 11 = 0 THEN NULL ELSE date('2024-01-01', '+' || ((seq.i * 3) % 700 + 1 + seq.i % 9) || ' days') END,
       round(4 + ((seq.i * 37) % 300) / 4.0, 2),
       cust.country
FROM seq JOIN cust ON cust.n = (seq.i * 7) % (SELECT count(*) FROM customers);

WITH RECURSIVE seq (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM seq WHERE i < 250),
  k (j) AS (SELECT 0 UNION ALL SELECT j + 1 FROM k WHERE j < 3)
INSERT INTO order_details (order_id, product_id, unit_price, quantity, discount)
SELECT seq.i, p.product_id, p.unit_price, 1 + (seq.i * 3 + k.j * 5) % 24,
       CASE WHEN (seq.i + k.j) % 7 = 0 THEN 0.10 WHEN (seq.i + k.j) % 13 = 0 THEN 0.05 ELSE 0 END
FROM seq JOIN k ON k.j <= seq.i % 4
JOIN products p ON p.product_id = 1 + ((seq.i * 3 + k.j * 11) % 40);

UPDATE orders SET order_total = COALESCE((SELECT round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) FROM order_details d WHERE d.order_id = orders.order_id), 0);

-- Views.
CREATE VIEW order_totals AS
SELECT o.order_id, o.customer_id, o.order_date,
       COUNT(*) AS lines,
       round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) AS total
FROM orders o JOIN order_details d ON d.order_id = o.order_id
GROUP BY o.order_id, o.customer_id, o.order_date;

CREATE VIEW sales_by_category AS
SELECT c.category_name, substr(o.order_date, 1, 4) AS year,
       round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) AS sales
FROM order_details d
JOIN orders o ON o.order_id = d.order_id
JOIN products p ON p.product_id = d.product_id
JOIN categories c ON c.category_id = p.category_id
GROUP BY c.category_name, substr(o.order_date, 1, 4);

CREATE VIEW employee_sales AS
SELECT e.employee_id, e.first_name || ' ' || e.last_name AS employee,
       m.first_name || ' ' || m.last_name AS manager,
       COUNT(o.order_id) AS orders, COALESCE(round(SUM(o.order_total), 2), 0) AS sales
FROM employees e
LEFT JOIN employees m ON m.employee_id = e.reports_to
LEFT JOIN orders o ON o.employee_id = e.employee_id
GROUP BY e.employee_id, e.first_name, e.last_name, m.first_name, m.last_name;

-- Triggers: an order's total follows its lines; price changes are logged.
CREATE TRIGGER order_details_total_insert AFTER INSERT ON order_details
BEGIN
  UPDATE orders SET order_total = round(order_total + NEW.unit_price * NEW.quantity * (1 - NEW.discount), 2)
  WHERE order_id = NEW.order_id;
END;

CREATE TRIGGER order_details_total_delete AFTER DELETE ON order_details
BEGIN
  UPDATE orders SET order_total = round(order_total - OLD.unit_price * OLD.quantity * (1 - OLD.discount), 2)
  WHERE order_id = OLD.order_id;
END;

CREATE TRIGGER order_details_total_update AFTER UPDATE ON order_details
BEGIN
  UPDATE orders SET order_total = COALESCE((SELECT round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) FROM order_details d WHERE d.order_id = OLD.order_id), 0)
  WHERE order_id = OLD.order_id;
  UPDATE orders SET order_total = COALESCE((SELECT round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) FROM order_details d WHERE d.order_id = NEW.order_id), 0)
  WHERE order_id = NEW.order_id;
END;

CREATE TRIGGER products_price_audit AFTER UPDATE OF unit_price ON products
WHEN OLD.unit_price <> NEW.unit_price
BEGIN
  INSERT INTO product_price_history (product_id, old_price, new_price, changed_at)
  VALUES (NEW.product_id, OLD.unit_price, NEW.unit_price, datetime('now'));
END;
