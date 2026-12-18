-- Harbor Foods sample database for Final Forge (PostgreSQL 12 or newer).
-- Harbor Foods is a fictional sample database written for Final Forge; all names and data are invented.
-- Run it in an empty database (for example: createdb harborfoods, then run
-- this file with psql or the SQL editor).  It is never run for you.
-- 13 tables, foreign keys (one self-reference), composite keys, CHECK
-- constraints, indexes, views, triggers and a function.  All data is made
-- up and generated the same way every time.

CREATE TABLE regions (
  region_id   integer PRIMARY KEY,
  region_name text NOT NULL UNIQUE
);

CREATE TABLE territories (
  territory_id   text PRIMARY KEY,
  territory_name text NOT NULL,
  region_id      integer NOT NULL REFERENCES regions (region_id)
);

CREATE TABLE employees (
  employee_id integer PRIMARY KEY,
  last_name   text NOT NULL,
  first_name  text NOT NULL,
  title       text,
  birth_date  date,
  hire_date   date NOT NULL,
  city        text,
  country     text,
  reports_to  integer REFERENCES employees (employee_id),
  CHECK (birth_date IS NULL OR hire_date > birth_date)
);

CREATE TABLE employee_territories (
  employee_id  integer NOT NULL REFERENCES employees (employee_id),
  territory_id text NOT NULL REFERENCES territories (territory_id),
  PRIMARY KEY (employee_id, territory_id)
);

CREATE TABLE categories (
  category_id   integer PRIMARY KEY,
  category_name text NOT NULL UNIQUE,
  description   text
);

CREATE TABLE suppliers (
  supplier_id  integer PRIMARY KEY,
  company_name text NOT NULL,
  contact_name text,
  city         text,
  country      text,
  phone        text
);

CREATE TABLE products (
  product_id        integer PRIMARY KEY,
  product_name      text NOT NULL,
  supplier_id       integer NOT NULL REFERENCES suppliers (supplier_id),
  category_id       integer NOT NULL REFERENCES categories (category_id),
  quantity_per_unit text,
  unit_price        numeric(10, 2) NOT NULL CHECK (unit_price >= 0),
  units_in_stock    integer NOT NULL DEFAULT 0 CHECK (units_in_stock >= 0),
  reorder_level     integer NOT NULL DEFAULT 0,
  discontinued      integer NOT NULL DEFAULT 0 CHECK (discontinued IN (0, 1))
);

CREATE TABLE shippers (
  shipper_id   integer PRIMARY KEY,
  company_name text NOT NULL,
  phone        text
);

CREATE TABLE customer_segments (
  segment_id  text PRIMARY KEY,
  description text NOT NULL
);

CREATE TABLE customers (
  customer_id  text PRIMARY KEY,
  company_name text NOT NULL,
  contact_name text,
  city         text,
  country      text NOT NULL,
  phone        text,
  segment_id   text REFERENCES customer_segments (segment_id)
);

CREATE TABLE orders (
  order_id      integer PRIMARY KEY,
  customer_id   text NOT NULL REFERENCES customers (customer_id),
  employee_id   integer NOT NULL REFERENCES employees (employee_id),
  shipper_id    integer NOT NULL REFERENCES shippers (shipper_id),
  order_date    date NOT NULL,
  required_date date,
  shipped_date  date,
  freight       numeric(10, 2) NOT NULL DEFAULT 0 CHECK (freight >= 0),
  ship_country  text,
  order_total   numeric(12, 2) NOT NULL DEFAULT 0,
  CHECK (shipped_date IS NULL OR shipped_date >= order_date)
);

CREATE TABLE order_details (
  order_id   integer NOT NULL REFERENCES orders (order_id) ON DELETE CASCADE,
  product_id integer NOT NULL REFERENCES products (product_id),
  unit_price numeric(10, 2) NOT NULL CHECK (unit_price >= 0),
  quantity   integer NOT NULL CHECK (quantity > 0),
  discount   numeric(3, 2) NOT NULL DEFAULT 0 CHECK (discount >= 0 AND discount <= 1),
  PRIMARY KEY (order_id, product_id)
);

CREATE TABLE product_price_history (
  history_id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  product_id integer NOT NULL REFERENCES products (product_id),
  old_price  numeric(10, 2) NOT NULL,
  new_price  numeric(10, 2) NOT NULL,
  changed_at timestamptz NOT NULL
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

-- 250 orders over about two years, one to four lines each.
INSERT INTO orders (order_id, customer_id, employee_id, shipper_id, order_date, required_date, shipped_date, freight, ship_country)
SELECT s.i, c.customer_id, 1 + (s.i * 5) % 9, 1 + s.i % 3,
       DATE '2024-01-01' + ((s.i * 3) % 700),
       DATE '2024-01-01' + ((s.i * 3) % 700 + 14),
       CASE WHEN s.i % 11 = 0 THEN NULL ELSE DATE '2024-01-01' + ((s.i * 3) % 700 + 1 + s.i % 9) END,
       round((4 + ((s.i * 37) % 300) / 4.0)::numeric, 2),
       c.country
FROM generate_series(1, 250) AS s (i)
JOIN (SELECT customer_id, country, row_number() OVER (ORDER BY customer_id) - 1 AS n FROM customers) c
  ON c.n = (s.i * 7) % (SELECT count(*) FROM customers);

INSERT INTO order_details (order_id, product_id, unit_price, quantity, discount)
SELECT s.i, p.product_id, p.unit_price, 1 + (s.i * 3 + k.j * 5) % 24,
       CASE WHEN (s.i + k.j) % 7 = 0 THEN 0.10 WHEN (s.i + k.j) % 13 = 0 THEN 0.05 ELSE 0 END
FROM generate_series(1, 250) AS s (i)
JOIN generate_series(0, 3) AS k (j) ON k.j <= s.i % 4
JOIN products p ON p.product_id = 1 + ((s.i * 3 + k.j * 11) % 40);

UPDATE orders SET order_total = COALESCE((SELECT round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) FROM order_details d WHERE d.order_id = orders.order_id), 0);

-- Views.
CREATE VIEW order_totals AS
SELECT o.order_id, o.customer_id, o.order_date,
       COUNT(*) AS lines,
       round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) AS total
FROM orders o JOIN order_details d ON d.order_id = o.order_id
GROUP BY o.order_id, o.customer_id, o.order_date;

CREATE VIEW sales_by_category AS
SELECT c.category_name, EXTRACT(YEAR FROM o.order_date)::integer AS year,
       round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) AS sales
FROM order_details d
JOIN orders o ON o.order_id = d.order_id
JOIN products p ON p.product_id = d.product_id
JOIN categories c ON c.category_id = p.category_id
GROUP BY c.category_name, EXTRACT(YEAR FROM o.order_date);

CREATE VIEW employee_sales AS
SELECT e.employee_id, e.first_name || ' ' || e.last_name AS employee,
       m.first_name || ' ' || m.last_name AS manager,
       COUNT(o.order_id) AS orders, COALESCE(round(SUM(o.order_total), 2), 0) AS sales
FROM employees e
LEFT JOIN employees m ON m.employee_id = e.reports_to
LEFT JOIN orders o ON o.employee_id = e.employee_id
GROUP BY e.employee_id, e.first_name, e.last_name, m.first_name, m.last_name;

-- A function: what a customer has bought.
CREATE FUNCTION customer_sales(p_customer text) RETURNS numeric
LANGUAGE sql STABLE AS $$
  SELECT COALESCE(SUM(order_total), 0) FROM orders WHERE customer_id = p_customer
$$;

-- Triggers: an order's total follows its lines; price changes are logged.
CREATE FUNCTION refresh_order_total() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP IN ('UPDATE', 'DELETE') THEN
    UPDATE orders SET order_total = COALESCE((SELECT round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) FROM order_details d WHERE d.order_id = OLD.order_id), 0)
    WHERE order_id = OLD.order_id;
  END IF;
  IF TG_OP IN ('INSERT', 'UPDATE') THEN
    UPDATE orders SET order_total = COALESCE((SELECT round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) FROM order_details d WHERE d.order_id = NEW.order_id), 0)
    WHERE order_id = NEW.order_id;
  END IF;
  RETURN NULL;
END
$$;

CREATE TRIGGER order_details_total AFTER INSERT OR UPDATE OR DELETE ON order_details
FOR EACH ROW EXECUTE FUNCTION refresh_order_total();

CREATE FUNCTION log_price_change() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO product_price_history (product_id, old_price, new_price, changed_at)
  VALUES (NEW.product_id, OLD.unit_price, NEW.unit_price, now());
  RETURN NEW;
END
$$;

CREATE TRIGGER products_price_audit AFTER UPDATE OF unit_price ON products
FOR EACH ROW WHEN (OLD.unit_price IS DISTINCT FROM NEW.unit_price)
EXECUTE FUNCTION log_price_change();
