-- Harbor Foods sample database for Final Forge (MySQL 8 or newer, InnoDB).
-- Harbor Foods is a fictional sample database written for Final Forge; all names and data are invented.
-- Run it in an empty database (for example: CREATE DATABASE harborfoods;
-- USE harborfoods; then run this file with the mysql client, which
-- understands the DELIMITER lines).  It is never run for you.
-- 13 tables, foreign keys (one self-reference), composite keys, CHECK
-- constraints, indexes, views, triggers and a procedure.  All data is made
-- up and generated the same way every time.

CREATE TABLE regions (
  region_id   int PRIMARY KEY,
  region_name varchar(60) NOT NULL UNIQUE
) ENGINE = InnoDB;

CREATE TABLE territories (
  territory_id   varchar(10) PRIMARY KEY,
  territory_name varchar(60) NOT NULL,
  region_id      int NOT NULL,
  CONSTRAINT fk_territories_region FOREIGN KEY (region_id) REFERENCES regions (region_id)
) ENGINE = InnoDB;

CREATE TABLE employees (
  employee_id int PRIMARY KEY,
  last_name   varchar(40) NOT NULL,
  first_name  varchar(40) NOT NULL,
  title       varchar(60),
  birth_date  date,
  hire_date   date NOT NULL,
  city        varchar(40),
  country     varchar(40),
  reports_to  int,
  CONSTRAINT fk_employees_reports_to FOREIGN KEY (reports_to) REFERENCES employees (employee_id),
  CONSTRAINT ck_employees_dates CHECK (birth_date IS NULL OR hire_date > birth_date)
) ENGINE = InnoDB;

CREATE TABLE employee_territories (
  employee_id  int NOT NULL,
  territory_id varchar(10) NOT NULL,
  PRIMARY KEY (employee_id, territory_id),
  CONSTRAINT fk_empterr_employee FOREIGN KEY (employee_id) REFERENCES employees (employee_id),
  CONSTRAINT fk_empterr_territory FOREIGN KEY (territory_id) REFERENCES territories (territory_id)
) ENGINE = InnoDB;

CREATE TABLE categories (
  category_id   int PRIMARY KEY,
  category_name varchar(40) NOT NULL UNIQUE,
  description   varchar(200)
) ENGINE = InnoDB;

CREATE TABLE suppliers (
  supplier_id  int PRIMARY KEY,
  company_name varchar(60) NOT NULL,
  contact_name varchar(60),
  city         varchar(40),
  country      varchar(40),
  phone        varchar(30)
) ENGINE = InnoDB;

CREATE TABLE products (
  product_id        int PRIMARY KEY,
  product_name      varchar(60) NOT NULL,
  supplier_id       int NOT NULL,
  category_id       int NOT NULL,
  quantity_per_unit varchar(40),
  unit_price        decimal(10, 2) NOT NULL,
  units_in_stock    int NOT NULL DEFAULT 0,
  reorder_level     int NOT NULL DEFAULT 0,
  discontinued      tinyint NOT NULL DEFAULT 0,
  CONSTRAINT fk_products_supplier FOREIGN KEY (supplier_id) REFERENCES suppliers (supplier_id),
  CONSTRAINT fk_products_category FOREIGN KEY (category_id) REFERENCES categories (category_id),
  CONSTRAINT ck_products_price CHECK (unit_price >= 0),
  CONSTRAINT ck_products_stock CHECK (units_in_stock >= 0),
  CONSTRAINT ck_products_discontinued CHECK (discontinued IN (0, 1))
) ENGINE = InnoDB;

CREATE TABLE shippers (
  shipper_id   int PRIMARY KEY,
  company_name varchar(60) NOT NULL,
  phone        varchar(30)
) ENGINE = InnoDB;

CREATE TABLE customer_segments (
  segment_id  varchar(4) PRIMARY KEY,
  description varchar(60) NOT NULL
) ENGINE = InnoDB;

CREATE TABLE customers (
  customer_id  varchar(5) PRIMARY KEY,
  company_name varchar(60) NOT NULL,
  contact_name varchar(60),
  city         varchar(40),
  country      varchar(40) NOT NULL,
  phone        varchar(30),
  segment_id   varchar(4),
  CONSTRAINT fk_customers_segment FOREIGN KEY (segment_id) REFERENCES customer_segments (segment_id)
) ENGINE = InnoDB;

CREATE TABLE orders (
  order_id      int PRIMARY KEY,
  customer_id   varchar(5) NOT NULL,
  employee_id   int NOT NULL,
  shipper_id    int NOT NULL,
  order_date    date NOT NULL,
  required_date date,
  shipped_date  date,
  freight       decimal(10, 2) NOT NULL DEFAULT 0,
  ship_country  varchar(40),
  order_total   decimal(12, 2) NOT NULL DEFAULT 0,
  CONSTRAINT fk_orders_customer FOREIGN KEY (customer_id) REFERENCES customers (customer_id),
  CONSTRAINT fk_orders_employee FOREIGN KEY (employee_id) REFERENCES employees (employee_id),
  CONSTRAINT fk_orders_shipper FOREIGN KEY (shipper_id) REFERENCES shippers (shipper_id),
  CONSTRAINT ck_orders_freight CHECK (freight >= 0),
  CONSTRAINT ck_orders_shipped CHECK (shipped_date IS NULL OR shipped_date >= order_date)
) ENGINE = InnoDB;

CREATE TABLE order_details (
  order_id   int NOT NULL,
  product_id int NOT NULL,
  unit_price decimal(10, 2) NOT NULL,
  quantity   int NOT NULL,
  discount   decimal(3, 2) NOT NULL DEFAULT 0,
  PRIMARY KEY (order_id, product_id),
  CONSTRAINT fk_details_order FOREIGN KEY (order_id) REFERENCES orders (order_id) ON DELETE CASCADE,
  CONSTRAINT fk_details_product FOREIGN KEY (product_id) REFERENCES products (product_id),
  CONSTRAINT ck_details_price CHECK (unit_price >= 0),
  CONSTRAINT ck_details_quantity CHECK (quantity > 0),
  CONSTRAINT ck_details_discount CHECK (discount >= 0 AND discount <= 1)
) ENGINE = InnoDB;

CREATE TABLE product_price_history (
  history_id bigint AUTO_INCREMENT PRIMARY KEY,
  product_id int NOT NULL,
  old_price  decimal(10, 2) NOT NULL,
  new_price  decimal(10, 2) NOT NULL,
  changed_at datetime NOT NULL,
  CONSTRAINT fk_history_product FOREIGN KEY (product_id) REFERENCES products (product_id)
) ENGINE = InnoDB;

CREATE INDEX idx_territories_region    ON territories (region_id);
CREATE INDEX idx_customers_country     ON customers (country);
CREATE INDEX idx_orders_date           ON orders (order_date);
CREATE INDEX idx_order_details_product ON order_details (product_id);

-- #include harborfoods-data.sql

-- 250 orders over about two years, one to four lines each.
INSERT INTO orders (order_id, customer_id, employee_id, shipper_id, order_date, required_date, shipped_date, freight, ship_country)
WITH RECURSIVE seq (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM seq WHERE i < 250),
  cust AS (SELECT customer_id, country, row_number() OVER (ORDER BY customer_id) - 1 AS n FROM customers)
SELECT seq.i, cust.customer_id, 1 + (seq.i * 5) % 9, 1 + seq.i % 3,
       DATE_ADD('2024-01-01', INTERVAL ((seq.i * 3) % 700) DAY),
       DATE_ADD('2024-01-01', INTERVAL ((seq.i * 3) % 700 + 14) DAY),
       CASE WHEN seq.i % 11 = 0 THEN NULL ELSE DATE_ADD('2024-01-01', INTERVAL ((seq.i * 3) % 700 + 1 + seq.i % 9) DAY) END,
       round(4 + ((seq.i * 37) % 300) / 4.0, 2),
       cust.country
FROM seq JOIN cust ON cust.n = (seq.i * 7) % (SELECT count(*) FROM customers);

INSERT INTO order_details (order_id, product_id, unit_price, quantity, discount)
WITH RECURSIVE seq (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM seq WHERE i < 250),
  k (j) AS (SELECT 0 UNION ALL SELECT j + 1 FROM k WHERE j < 3)
SELECT seq.i, p.product_id, p.unit_price, 1 + (seq.i * 3 + k.j * 5) % 24,
       CASE WHEN (seq.i + k.j) % 7 = 0 THEN 0.10 WHEN (seq.i + k.j) % 13 = 0 THEN 0.05 ELSE 0 END
FROM seq JOIN k ON k.j <= seq.i % 4
JOIN products p ON p.product_id = 1 + ((seq.i * 3 + k.j * 11) % 40);

UPDATE orders SET order_total = COALESCE((SELECT round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) FROM order_details d WHERE d.order_id = orders.order_id), 0);

-- Views.
CREATE VIEW order_totals AS
SELECT o.order_id, o.customer_id, o.order_date,
       COUNT(*) AS `lines`,
       round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) AS total
FROM orders o JOIN order_details d ON d.order_id = o.order_id
GROUP BY o.order_id, o.customer_id, o.order_date;

CREATE VIEW sales_by_category AS
SELECT c.category_name, YEAR(o.order_date) AS `year`,
       round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) AS sales
FROM order_details d
JOIN orders o ON o.order_id = d.order_id
JOIN products p ON p.product_id = d.product_id
JOIN categories c ON c.category_id = p.category_id
GROUP BY c.category_name, YEAR(o.order_date);

CREATE VIEW employee_sales AS
SELECT e.employee_id, CONCAT(e.first_name, ' ', e.last_name) AS employee,
       CONCAT(m.first_name, ' ', m.last_name) AS manager,
       COUNT(o.order_id) AS orders, COALESCE(round(SUM(o.order_total), 2), 0) AS sales
FROM employees e
LEFT JOIN employees m ON m.employee_id = e.reports_to
LEFT JOIN orders o ON o.employee_id = e.employee_id
GROUP BY e.employee_id, e.first_name, e.last_name, m.first_name, m.last_name;

DELIMITER $$

-- A procedure: what a customer has bought.
CREATE PROCEDURE customer_sales(IN p_customer varchar(5))
BEGIN
  SELECT COALESCE(SUM(order_total), 0) AS sales FROM orders WHERE customer_id = p_customer;
END$$

-- Triggers: an order's total follows its lines; price changes are logged.
CREATE TRIGGER order_details_total_insert AFTER INSERT ON order_details
FOR EACH ROW
BEGIN
  UPDATE orders SET order_total = round(order_total + NEW.unit_price * NEW.quantity * (1 - NEW.discount), 2)
  WHERE order_id = NEW.order_id;
END$$

CREATE TRIGGER order_details_total_delete AFTER DELETE ON order_details
FOR EACH ROW
BEGIN
  UPDATE orders SET order_total = round(order_total - OLD.unit_price * OLD.quantity * (1 - OLD.discount), 2)
  WHERE order_id = OLD.order_id;
END$$

CREATE TRIGGER order_details_total_update AFTER UPDATE ON order_details
FOR EACH ROW
BEGIN
  UPDATE orders SET order_total = COALESCE((SELECT round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) FROM order_details d WHERE d.order_id = OLD.order_id), 0)
  WHERE order_id = OLD.order_id;
  UPDATE orders SET order_total = COALESCE((SELECT round(SUM(d.unit_price * d.quantity * (1 - d.discount)), 2) FROM order_details d WHERE d.order_id = NEW.order_id), 0)
  WHERE order_id = NEW.order_id;
END$$

CREATE TRIGGER products_price_audit AFTER UPDATE ON products
FOR EACH ROW
BEGIN
  IF NOT (OLD.unit_price <=> NEW.unit_price) THEN
    INSERT INTO product_price_history (product_id, old_price, new_price, changed_at)
    VALUES (NEW.product_id, OLD.unit_price, NEW.unit_price, NOW());
  END IF;
END$$

DELIMITER ;
