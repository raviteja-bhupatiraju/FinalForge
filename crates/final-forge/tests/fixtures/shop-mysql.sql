-- The sample shop of ide_db_module's server tests, for MySQL (CCL_TEST_MYSQL).
-- Load it into an empty database: ~/tools/dbservers.sh seed (see docs: 'Trying the server engines').
DROP VIEW IF EXISTS order_totals;
SET FOREIGN_KEY_CHECKS=0; DROP TABLE IF EXISTS order_items, orders, customers, products, categories, type_samples; SET FOREIGN_KEY_CHECKS=1;
CREATE TABLE categories (
  id integer PRIMARY KEY,
  name varchar(60) NOT NULL UNIQUE,
  parent_id integer REFERENCES categories (id) ON DELETE SET NULL
);
CREATE TABLE products (
  id integer PRIMARY KEY,
  sku char(8) NOT NULL UNIQUE,
  name varchar(100) NOT NULL,
  category_id integer NOT NULL REFERENCES categories (id) ON DELETE RESTRICT,
  price numeric(10,2) NOT NULL DEFAULT 0,
  in_stock boolean NOT NULL DEFAULT 1
);
CREATE TABLE customers (
  id integer AUTO_INCREMENT PRIMARY KEY,
  name text NOT NULL,
  email varchar(200) UNIQUE,
  created_at timestamp NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE TABLE orders (
  id integer PRIMARY KEY,
  customer_id integer NOT NULL REFERENCES customers (id) ON DELETE CASCADE,
  ordered_on date NOT NULL,
  status varchar(10) NOT NULL DEFAULT 'new',
  note text
);
CREATE TABLE order_items (
  order_id integer NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
  line_no smallint NOT NULL,
  product_id integer NOT NULL REFERENCES products (id),
  quantity integer NOT NULL,
  unit_price numeric(10,2) NOT NULL,
  PRIMARY KEY (order_id, line_no)
);
CREATE VIEW order_totals AS
  SELECT o.id AS order_id, c.name AS customer, sum(i.quantity * i.unit_price) AS total
  FROM orders o JOIN customers c ON c.id = o.customer_id JOIN order_items i ON i.order_id = o.id
  GROUP BY o.id, c.name;
CREATE TABLE type_samples (id integer PRIMARY KEY, n decimal(38,10), d date, tm time(1), ts datetime(6), g char(36), t text, j json);
INSERT INTO categories (id, name, parent_id) VALUES (1, 'Hardware', NULL), (2, 'Tools', 1), (3, 'Garden', NULL), (4, 'Fasteners', 1);
INSERT INTO products (id, sku, name, category_id, price, in_stock) VALUES
  (1, 'HM-00001', 'Claw hammer', 2, 19.99, 1), (2, 'SD-00002', 'Screwdriver set', 2, 24.50, 1),
  (3, 'RK-00003', 'Leaf rake', 3, 15.00, 0), (4, 'NL-00004', 'Nails (500)', 4, 6.25, 1);
INSERT INTO customers (id, name, email) VALUES (1, 'Ada Lovelace', 'ada@example.com'), (2, 'Alan Turing', 'alan@example.com'), (3, 'Grace Hopper', NULL);
INSERT INTO orders (id, customer_id, ordered_on, status, note) VALUES (1, 1, '2024-04-01', 'paid', 'first order'), (2, 1, '2024-04-15', 'shipped', NULL), (3, 2, '2024-05-01', 'new', NULL);
INSERT INTO order_items VALUES (1, 1, 1, 1, 19.99), (1, 2, 4, 2, 6.25), (2, 1, 2, 1, 24.50), (3, 1, 3, 3, 15.00);
